//! Indexed lookups for `filter` and its relatives by equal fields.
//!
//! `users flatMap (user) -> products filter (product) -> product.ownerId ==
//! user.id` tests every pair and costs `O(users × products)`, and so do
//! `products[?($.ownerId == user.id)]`, `firstWith`, `some`, `indexWhere` and
//! `countBy`. When the condition is a comparison of a field of the item with
//! an outer value, or starts with such comparisons joined by `&&`, the values
//! can be looked up in an index of the array, which passes over the items
//! that do not match. Conditions that follow are evaluated for the matching
//! items only. The index is built once a condition has tested as many items
//! of one array as the array has, so a filter that runs once does not pay
//! for it, and neither do searches that stop after a few items. Anything else, including an item or a value the index does not
//! cover, takes the ordinary path, so results and errors are unchanged.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use lina_tree::{BinaryOp, SelectorModifier, Span};
use lina_value::Value;

use crate::error::Result;
use crate::eval::{Closure, Interp};
use crate::node::{NameSel, Node, SelectorNode, Template};
use crate::ops;
use crate::stdlib::util::index_value;

/// Shorter arrays are scanned faster than they are indexed.
const MIN_ITEMS: usize = 16;
/// The items indexed between two checks of the deadline.
const CHECK_ITEMS: usize = 4096;
/// The most an index takes for each item (129 bytes measured with 300,000
/// different keys): a slot of the hash table, which may be less than half
/// full, and the list of positions.
const ITEM_BYTES: u64 = 160;

/// For keys that no input chooses: addresses and hashes.
type FastHash = foldhash::fast::RandomState;

static TRUE: Value = Value::Bool(true);

/// The comparisons a condition starts with that an index can answer.
struct Plan<'n> {
    fields: Vec<Field<'n>>,
    /// Whether other conditions follow.
    more: bool,
}

/// One condition on a field of the item.
struct Field<'n> {
    item: Path<'n>,
    wanted: Wanted<'n>,
}

/// What a field must equal.
enum Wanted<'n> {
    /// `item.a == outer.b`, with the slot or the capture that holds `outer`.
    Outer(&'n Node, Path<'n>),
    /// `item.a == "text"`
    Const(&'n Value),
    /// `item.a`, which must be a Boolean.
    True,
}

/// The fields selected one after the other, the outermost first.
type Path<'n> = Vec<&'n NameSel>;

/// The array each condition of a run tested last, by the address of the
/// condition.
#[derive(Default)]
pub(crate) struct Lookups(HashMap<usize, Tested, FastHash>);

struct Tested {
    /// Keeps the condition's address from being used again.
    _template: Arc<Template>,
    /// The address of the array's items. Another array may take it over
    /// unless the state holds the array.
    items: usize,
    state: State,
}

enum State {
    /// The condition has no comparison an index can answer, whatever the
    /// array.
    Unplanned,
    /// The items were tested one by one.
    Scanned {
        scans: usize,
        tested: usize,
    },
    /// Some item has a field the index does not cover.
    Unsuitable,
    Indexed(Arc<Index>),
}

struct Index {
    /// Keeps the array's address from being used again.
    _items: Arc<[Value]>,
    hasher: RandomState,
    /// The positions of the items by the hash of their fields, ascending.
    /// Different fields may share a hash.
    positions: HashMap<u64, Vec<usize>, FastHash>,
}

/// The items for which the comparisons of a plan hold.
pub(crate) struct Hits<'n> {
    index: Arc<Index>,
    plan: Plan<'n>,
    wanted: Vec<Value>,
}

/// Calls `found` with the position of each item for which `criteria` holds,
/// in order, until it returns false. The criteria gets the item and, when
/// `given` is 2, its position; `test` reads the Boolean it returns. Items
/// the index passes over count as the calls would, so errors and limits stop
/// where they do.
pub(crate) fn matches(
    interp: &mut Interp<'_>,
    criteria: &Value,
    list: &Value,
    given: usize,
    span: Span,
    test: fn(&Value) -> Result<bool>,
    mut found: impl FnMut(usize, Value) -> Result<bool>,
) -> Result<()> {
    let array = match list.plain() {
        Value::Array(items) => Some(items),
        _ => None,
    };
    let condition = lambda(interp, criteria, given);
    if let Some(items) = array
        && let Some(closure) = condition
        && let Some(hits) = hits(
            interp,
            &closure.template,
            &closure.template.body,
            0,
            |node| match node {
                Node::Capture(index) => closure.captures.get(*index as usize),
                _ => None,
            },
            items,
        )?
    {
        // The items before `next` are done.
        let mut next = 0;
        for (position, item) in hits.items(items) {
            let after = position.saturating_add(1);
            let holds = if hits.plan.more {
                pass_over(interp, criteria, items, next..position, given, span)?;
                test(&call(interp, criteria, item, position, given, span)?)?
            } else {
                pass_over(interp, criteria, items, next..after, given, span)?;
                true
            };
            next = after;
            if holds && !found(position, item.clone())? {
                return Ok(());
            }
        }
        return pass_over(interp, criteria, items, next..items.len(), given, span);
    }
    let mut tested = 0;
    for (position, item) in list
        .items()
        .iter()
        .flat_map(|items| items.iter())
        .enumerate()
    {
        tested = position.saturating_add(1);
        if test(&call(interp, criteria, &item, position, given, span)?)? && !found(position, item)?
        {
            break;
        }
    }
    if let (Some(items), Some(closure)) = (array, condition) {
        scanned(interp, &closure.template.body, items, tested);
    }
    Ok(())
}

/// Calls `criteria` with an item, which counts as a step of its own.
fn call(
    interp: &mut Interp<'_>,
    criteria: &Value,
    item: &Value,
    position: usize,
    given: usize,
    span: Span,
) -> Result<Value> {
    interp.tick(1)?;
    if given == 1 {
        interp.call(criteria, std::slice::from_ref(item), span)
    } else {
        interp.call(criteria, &[item.clone(), index_value(position)], span)
    }
}

/// Counts the calls for the items in `range`, whose results are known. When
/// they would reach a limit, makes them, to fail where they do.
fn pass_over(
    interp: &mut Interp<'_>,
    criteria: &Value,
    items: &[Value],
    range: Range<usize>,
    given: usize,
    span: Span,
) -> Result<()> {
    if range.is_empty() || interp.count_skipped_calls(range.len())? {
        return Ok(());
    }
    for (position, item) in items.iter().enumerate().take(range.end).skip(range.start) {
        call(interp, criteria, item, position, given, span)?;
    }
    Ok(())
}

/// The closure `criteria` is, when its body alone decides what a call with
/// `given` arguments returns: a lambda of untyped parameters.
fn lambda<'v>(interp: &Interp<'_>, criteria: &'v Value, given: usize) -> Option<&'v Closure> {
    let Value::Function(function) = criteria.plain() else {
        return None;
    };
    let closure = function.downcast::<Closure>()?;
    let template = &closure.template;
    let plain = (1..=given).contains(&template.params.len())
        && template.ret.is_none()
        && template.params.iter().all(|param| param.ty.is_none());
    // A callback from another script needs a full call.
    (plain && Arc::ptr_eq(&interp.origin, &closure.origin)).then_some(closure)
}

/// The items of an array for which `condition` may hold, when an index can
/// tell; `None` when the caller must test every item, and then report how
/// many it tested to [`scanned`]. The condition is part of `template`. It
/// reads the item from `slot`, the position from the next slot, and the
/// outer values, which are the same for every item, through `outer`.
pub(crate) fn hits<'n, 'v>(
    interp: &mut Interp<'_>,
    template: &Arc<Template>,
    condition: &'n Node,
    slot: u32,
    outer: impl Fn(&Node) -> Option<&'v Value>,
    items: &Arc<[Value]>,
) -> Result<Option<Hits<'n>>> {
    if items.len() < MIN_ITEMS || interp.options().probe.is_some() {
        return Ok(None);
    }
    if !interp.lookups.ready(template, condition, slot, items) {
        return Ok(None);
    }
    let Some(plan) = plan(condition, slot) else {
        return Ok(None);
    };
    let wanted = plan.fields.iter().map(|field| {
        match &field.wanted {
            Wanted::Outer(node, path) => scalar(outer(node)?, path),
            Wanted::Const(value) => scalar(value, &[]),
            Wanted::True => Some(&TRUE),
        }
        .cloned()
    });
    let Some(wanted) = wanted.collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    let index = index(interp, condition, &plan, items)?;
    Ok(index.map(|index| Hits {
        index,
        plan,
        wanted,
    }))
}

/// Records that `condition` was tested on `count` of the items one by one.
pub(crate) fn scanned(
    interp: &mut Interp<'_>,
    condition: &Node,
    items: &Arc<[Value]>,
    count: usize,
) {
    if items.len() >= MIN_ITEMS
        && let Some(tested) = interp.lookups.0.get_mut(&address(condition))
        && tested.items == items.as_ptr() as usize
        && let State::Scanned { scans, tested } = &mut tested.state
    {
        *scans = scans.saturating_add(1);
        *tested = tested.saturating_add(count);
    }
}

fn address(condition: &Node) -> usize {
    std::ptr::from_ref(condition) as usize
}

/// The plan for `condition` on the item in `slot`, when it starts with
/// comparisons an index can answer, one of them with an outer value.
fn plan(condition: &Node, slot: u32) -> Option<Plan<'_>> {
    let mut fields = Vec::new();
    // The conditions joined by `&&`, the next one to run last.
    let mut conditions = vec![condition];
    while let Some(condition) = conditions.pop() {
        if let Node::And(left, right, _) = condition {
            conditions.push(right);
            conditions.push(left);
        } else if let Some(field) = field(condition, slot) {
            fields.push(field);
        } else {
            conditions.push(condition);
            break;
        }
    }
    // With constants alone every scan of the array finds the same items.
    let outer = |field: &Field<'_>| matches!(field.wanted, Wanted::Outer(..));
    fields.iter().any(outer).then_some(Plan {
        fields,
        more: !conditions.is_empty(),
    })
}

/// The condition on a field of the item in `slot` that `node` is.
fn field(node: &Node, slot: u32) -> Option<Field<'_>> {
    let is_item = |node: &Node| matches!(node, Node::Local(local) if *local == slot);
    let Node::Binary {
        op: BinaryOp::Eq,
        left,
        right,
        ..
    } = node
    else {
        let (target, item) = path(node);
        return is_item(target).then_some(Field {
            item,
            wanted: Wanted::True,
        });
    };
    let (left, right) = (path(left), path(right));
    let (item, (target, wanted)) = if is_item(left.0) {
        (left.1, right)
    } else if is_item(right.0) {
        (right.1, left)
    } else {
        return None;
    };
    let wanted = match target {
        // The item and its position differ from item to item.
        Node::Local(local) if *local == slot || *local == slot.saturating_add(1) => return None,
        Node::Local(_) | Node::Capture(_) => Wanted::Outer(target, wanted),
        Node::Const(value) if wanted.is_empty() => Wanted::Const(value),
        _ => return None,
    };
    Some(Field { item, wanted })
}

/// The fields `node` selects, and what it selects them from.
fn path(mut node: &Node) -> (&Node, Path<'_>) {
    let mut fields = Vec::new();
    while let Node::Select {
        target,
        selector: SelectorNode::Field(name),
        modifier: SelectorModifier::None,
        ..
    } = node
    {
        fields.push(name);
        node = target;
    }
    fields.reverse();
    (node, fields)
}

impl Field<'_> {
    /// The value of the field in `item`, when the index covers it.
    fn of<'v>(&self, item: &'v Value) -> Option<&'v Value> {
        let value = scalar(item, &self.item)?;
        // Another value than a Boolean is an error as a condition.
        (!matches!(self.wanted, Wanted::True) || matches!(value, Value::Bool(_))).then_some(value)
    }
}

/// The value at `path` in `value`, when selecting it only goes through
/// objects and nulls and gives a value the index covers. A field that is
/// missing is null, and equals null.
fn scalar<'v>(value: &'v Value, path: &[&NameSel]) -> Option<&'v Value> {
    let mut value = value.plain();
    for name in path {
        value = match value {
            Value::Null => return Some(value),
            Value::Object(object) => object
                .get_entry(&name.name, name.namespace_uri.as_deref())
                .map_or(&lina_value::NULL, |(_, value)| value.plain()),
            _ => return None,
        };
    }
    matches!(
        value,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)
    )
    .then_some(value)
}

impl Lookups {
    /// Whether `condition` has an index of `items`, or has tested so many of
    /// them that building one pays off.
    fn ready(
        &mut self,
        template: &Arc<Template>,
        condition: &Node,
        slot: u32,
        items: &Arc<[Value]>,
    ) -> bool {
        const NEW: State = State::Scanned {
            scans: 0,
            tested: 0,
        };
        let start = items.as_ptr() as usize;
        let tested = self.0.entry(address(condition)).or_insert_with(|| Tested {
            _template: template.clone(),
            items: start,
            state: match plan(condition, slot) {
                Some(_) => NEW,
                None => State::Unplanned,
            },
        });
        if tested.items != start && !matches!(tested.state, State::Unplanned) {
            tested.items = start;
            tested.state = NEW;
        }
        match tested.state {
            State::Unplanned | State::Unsuitable => false,
            State::Scanned { scans, tested } => {
                tested >= items.len() && tested / MIN_ITEMS >= scans
            }
            State::Indexed(_) => true,
        }
    }
}

/// The index of `items` for `condition`, built when there is none.
fn index(
    interp: &mut Interp<'_>,
    condition: &Node,
    plan: &Plan<'_>,
    items: &Arc<[Value]>,
) -> Result<Option<Arc<Index>>> {
    if let Some(tested) = interp.lookups.0.get(&address(condition))
        && let State::Indexed(index) = &tested.state
    {
        return Ok(Some(index.clone()));
    }
    let index = Index::build(interp, plan, items)?.map(Arc::new);
    if let Some(tested) = interp.lookups.0.get_mut(&address(condition)) {
        tested.state = match &index {
            Some(index) => State::Indexed(index.clone()),
            None => State::Unsuitable,
        };
    }
    Ok(index)
}

impl Hits<'_> {
    /// Whether other conditions follow the comparisons that hold.
    pub(crate) fn more(&self) -> bool {
        self.plan.more
    }

    /// The items for which the comparisons hold, with their positions, in
    /// order.
    pub(crate) fn items<'a>(
        &'a self,
        items: &'a [Value],
    ) -> impl Iterator<Item = (usize, &'a Value)> {
        let mut hasher = self.index.hasher.build_hasher();
        for value in &self.wanted {
            value.hash(&mut hasher);
        }
        let positions = self.index.positions.get(&hasher.finish());
        positions.into_iter().flatten().filter_map(|&position| {
            let item = items.get(position)?;
            self.plan
                .fields
                .iter()
                .zip(&self.wanted)
                .all(|(field, wanted)| {
                    field
                        .of(item)
                        .is_some_and(|value| ops::equals(value, wanted))
                })
                .then_some((position, item))
        })
    }
}

impl Index {
    /// The index of `items` by the plan's fields, when it covers every item
    /// and leaves the run at least half of the memory it may still use.
    fn build(interp: &Interp<'_>, plan: &Plan<'_>, items: &Arc<[Value]>) -> Result<Option<Index>> {
        let size = ITEM_BYTES.saturating_mul(items.len() as u64);
        if let Some(memory) = &interp.watch().memory
            && size > memory.left() / 2
        {
            return Ok(None);
        }
        let mut index = Index {
            _items: items.clone(),
            hasher: RandomState::new(),
            positions: HashMap::default(),
        };
        for (position, item) in items.iter().enumerate() {
            if position % CHECK_ITEMS == CHECK_ITEMS - 1 {
                interp.check_interrupt()?;
            }
            let mut hasher = index.hasher.build_hasher();
            for field in &plan.fields {
                let Some(value) = field.of(item) else {
                    return Ok(None);
                };
                value.hash(&mut hasher);
            }
            let positions = index.positions.entry(hasher.finish()).or_default();
            positions.push(position);
        }
        Ok(Some(index))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::State;
    use crate::eval::Interp;
    use crate::{CompileOptions, EvalStats, NoModules, RunOptions, compile};

    /// 20 items whose keys are numbers, texts, null and missing.
    const ITEMS: &str = r#"([
        {k: null, n: 1}, {n: 2}, {k: "1", n: 3}, {k: 1.0, k: 9, n: 4},
        {k @(x: 1): 1, n: 5}, {k: true, n: 6}
    ] ++ ((7 to 20) map ((n) -> {k: n mod 4, m: {k: n mod 3}, n: n})))"#;

    struct Outcome {
        result: String,
        stats: EvalStats,
        /// The criteria that filtered with an index.
        indexed: usize,
    }

    /// Filters `items` by `criteria` for each `o` of `keys`.
    fn eval(items: &str, keys: &str, criteria: &str, options: &RunOptions) -> Outcome {
        let body = format!("(xs filter ({criteria})) map ((x) -> x.n)");
        eval_body(items, keys, &body, options)
    }

    /// Evaluates `body` for each `o` of `keys`, with `items` in `xs`.
    fn eval_body(items: &str, keys: &str, body: &str, options: &RunOptions) -> Outcome {
        let source = format!(
            "%lina 0.1\nimport * from lina::core::Arrays\noutput application/json\n\
             var xs = {items}\n---\n{keys} map ((o) -> {body})"
        );
        let parsed = lina_lower::parse(&source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
            .unwrap_or_else(|errors| panic!("{body}: {}", errors[0].message));
        let inputs = HashMap::new();
        let mut interp = Interp::new(&program, options, &inputs);
        let result = match interp.run_main() {
            Ok(value) => format!("{value:?}"),
            Err(error) => format!("error: {}", error.message),
        };
        Outcome {
            result,
            stats: interp.stats(),
            indexed: interp
                .lookups
                .0
                .values()
                .filter(|filtered| matches!(filtered.state, State::Indexed(_)))
                .count(),
        }
    }

    /// `criteria` with captured fields read in a way no index covers.
    fn ordinary(criteria: &str) -> String {
        criteria
            .replace("o.", "(o default o).")
            .replace("== x.k &&", "== (x default x).k &&")
            .replace("== k)", "== (k default k))")
    }

    /// Checks `criteria` against the same criteria with `o` read through
    /// `(o default o)`, which takes the ordinary path.
    #[track_caller]
    fn same_as_ordinary(items: &str, keys: &str, criteria: &str, indexed: bool) {
        let options = RunOptions::default();
        let fast = eval(items, keys, criteria, &options);
        let slow_criteria = ordinary(criteria);
        let ordinary = eval(items, keys, &slow_criteria, &options);
        assert_eq!(ordinary.indexed, 0, "for {slow_criteria}");
        assert_eq!(fast.indexed, usize::from(indexed), "for {criteria}");
        assert_eq!(fast.result, ordinary.result, "for {criteria}");
        assert_eq!(fast.stats, ordinary.stats, "for {criteria}");
    }

    #[test]
    fn finds_what_equality_finds() {
        let keys = r#"[{k: 1}, {k: 1.00}, {k: "1"}, {k: null}, {}, {k: true}, {k: 9}, {k: 0}]"#;
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k", true);
        same_as_ordinary(ITEMS, keys, "(x) -> o.k == x.k", true);
        same_as_ordinary(ITEMS, keys, "(x, index) -> x.k == o.k", true);
        same_as_ordinary(ITEMS, keys, "(x) -> x.m.k == o.k", true);
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.missing.k", true);
    }

    #[test]
    fn conditions_joined_by_and_find_what_the_criteria_finds() {
        let keys = r#"[{k: 1, j: 1}, {k: 1.0, j: 2}, {k: 2, j: 0}, {k: null}, {k: 3, j: 1}]"#;
        for criteria in [
            "(x) -> x.k == o.k && x.m.k == o.j",
            "(x) -> x.m.k == 1 && x.k == o.k",
            "(x) -> x.k == o.k && x.n > 10",
            "(x) -> x.k == o.k && (x.m.k == o.j && x.n > 10)",
            "(x, index) -> x.k == o.k && index > 8 && x.m.k == o.j",
            "(x) -> x.k == o.k && (x.n == 5 || x.n == 9)",
            "(x) -> x.k == o.k && sizeOf(xs filter ((y) -> y.k == x.k && y.n < o.k)) > 0",
        ] {
            let options = RunOptions::default();
            let fast = eval(ITEMS, keys, criteria, &options);
            let ordinary = eval(ITEMS, keys, &ordinary(criteria), &options);
            assert_eq!(ordinary.indexed, 0, "for {criteria}");
            assert!(fast.indexed > 0, "for {criteria}");
            assert_eq!(fast.result, ordinary.result, "for {criteria}");
            assert_eq!(fast.stats, ordinary.stats, "for {criteria}");
        }
    }

    #[test]
    fn a_boolean_field_joins_the_index() {
        let items = "((1 to 20) map ((n) -> {on: (n mod 2) == 0, k: n mod 3, n: n}))";
        let keys = "[{k: 0}, {k: 1}, {k: 2}]";
        same_as_ordinary(items, keys, "(x) -> x.on && x.k == o.k", true);
        same_as_ordinary(items, keys, "(x) -> x.k == o.k && x.on", true);
        // A field that is not a Boolean fails, but only where `&&` reads it.
        let odd = format!("({items} + {{on: 1, k: 1, n: 21}})");
        same_as_ordinary(
            &odd,
            "[{k: 0}, {k: 2}, {k: 1}]",
            "(x) -> x.k == o.k && x.on",
            false,
        );
        let result = eval(
            &odd,
            keys,
            "(x) -> x.on && x.k == o.k",
            &RunOptions::default(),
        )
        .result;
        assert!(result.starts_with("error: "), "{result}");
    }

    #[test]
    fn a_later_condition_fails_where_the_calls_do() {
        let keys = "[{k: 0}, {k: 1}, {k: 2}]";
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k && 1 / (x.n - 17) > 0", true);
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k && x.n", false);
    }

    /// Checks `body` against the same body with `o` read in a way no index
    /// covers, also with every step limit that stops it near its end.
    #[track_caller]
    fn body_same_as_ordinary(items: &str, keys: &str, body: &str, indexed: bool) {
        let mut options = RunOptions::default();
        let fast = eval_body(items, keys, body, &options);
        let slow_body = ordinary(body);
        let slow = eval_body(items, keys, &slow_body, &options);
        assert_eq!(slow.indexed, 0, "for {slow_body}");
        assert_eq!(fast.indexed, usize::from(indexed), "for {body}");
        assert_eq!(fast.result, slow.result, "for {body}");
        assert_eq!(fast.stats, slow.stats, "for {body}");
        for max_steps in fast.stats.steps.saturating_sub(45)..fast.stats.steps {
            options.limits.max_steps = max_steps;
            let fast = eval_body(items, keys, body, &options);
            let slow = eval_body(items, keys, &slow_body, &options);
            assert_eq!(fast.result, slow.result, "for {body} in {max_steps} steps");
            assert_eq!(fast.stats, slow.stats, "for {body} in {max_steps} steps");
        }
    }

    #[test]
    fn filter_selectors_use_the_index() {
        let keys = r#"[{k: 1}, {k: 1.00}, {k: "1"}, {k: null}, {}, {k: 77}, {k: 0}]"#;
        for body in [
            "xs[?($.k == o.k)]",
            "xs[?(o.k == $.k)].n",
            "xs[?($.k == o.k && $.n > 10)]",
            "xs[?($.k == o.k && $$ > 10)]",
            "xs[?($.m.k == 1 && $.k == o.k)]",
            "do { var k = o.k --- xs[?($.k == k)] }",
        ] {
            body_same_as_ordinary(ITEMS, keys, body, true);
        }
        body_same_as_ordinary(ITEMS, keys, "xs[?($.k == o.k && 1 / ($.n - 8) > 0)]", true);
        body_same_as_ordinary(ITEMS, keys, "xs[?($$ == o.k)]", false);
        // The position differs from item to item: it is no outer value.
        body_same_as_ordinary(ITEMS, keys, "xs[?($.k == $$)]", false);
        body_same_as_ordinary(ITEMS, keys, "xs[?($.k == $$ && $.k == o.k)]", false);
        body_same_as_ordinary(ITEMS, keys, "xs[?($.k == o.k && $.k == $$)]", true);
        body_same_as_ordinary(ITEMS, keys, "xs[?($.n > 9 && $.k == o.k)]", false);
        body_same_as_ordinary(ITEMS, "[{k: 1}]", "xs[?($.k == o.k)]", false);
    }

    #[test]
    fn functions_that_stop_at_the_first_item_use_the_index() {
        let keys = r#"[{k: 88}, {k: 1}, {k: "1"}, {k: null}, {k: 3}, {k: 88}, {k: 0}]"#;
        for body in [
            "xs firstWith ((x, index) -> x.k == o.k)",
            "xs firstWith ((x, index) -> x.k == o.k && index > 9)",
            "xs some ((x) -> x.k == o.k)",
            "xs some ((x) -> x.k == o.k && x.n > 9)",
            "xs indexWhere ((x) -> x.k == o.k)",
            "xs countBy ((x) -> x.k == o.k)",
            "xs countBy ((x) -> x.k == o.k && x.n > 9)",
        ] {
            body_same_as_ordinary(ITEMS, keys, body, true);
        }
    }

    #[test]
    fn early_matches_build_no_index() {
        // Each call tests one item, however many calls there are.
        let keys = "((1 to 50) map ((k) -> {k: null}))";
        for body in [
            "xs firstWith ((x, index) -> x.k == o.k)",
            "xs some ((x) -> x.k == o.k)",
        ] {
            body_same_as_ordinary(ITEMS, keys, body, false);
        }
    }

    #[test]
    fn other_criteria_take_the_ordinary_path() {
        let keys = "[{k: 1}, {k: 2}, {k: 3}]";
        same_as_ordinary(ITEMS, keys, "(x) -> x.k != o.k", false);
        same_as_ordinary(ITEMS, keys, "(x: Object) -> x.k == o.k", false);
        same_as_ordinary(ITEMS, keys, "(x, index) -> index == o.k", false);
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k?", false);
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k || x.n == o.k", false);
        same_as_ordinary(ITEMS, keys, "(x) -> x.n > 3 && x.k == o.k", false);
        same_as_ordinary(ITEMS, keys, "(x) -> x.m.k == 1 && x.k == 1", false);
    }

    #[test]
    fn one_filter_builds_no_index() {
        same_as_ordinary(ITEMS, "[{k: 1}]", "(x) -> x.k == o.k", false);
    }

    #[test]
    fn values_the_index_does_not_cover_take_the_ordinary_path() {
        let keys = "[{k: 1}, {k: 2}, {k: [1]}]";
        // A key that is an array, and an item that has no fields.
        for odd in ["{k: [1], n: 21}", "5"] {
            same_as_ordinary(
                &format!("(({ITEMS}) + ({odd}))"),
                keys,
                "(x) -> x.k == o.k",
                false,
            );
        }
        // The wanted value is an array.
        same_as_ordinary(ITEMS, keys, "(x) -> x.k == o.k", true);
    }

    #[test]
    fn stops_at_the_step_limit_as_the_calls_do() {
        let keys = "[{k: 1}, {k: 2}, {k: 3}]";
        for criteria in ["(x) -> x.k == o.k", "(x) -> x.k == o.k && x.n > 9"] {
            let default = RunOptions::default();
            let steps = eval(ITEMS, keys, criteria, &default).stats.steps;
            for max_steps in steps - 45..=steps {
                let mut options = RunOptions::default();
                options.limits.max_steps = max_steps;
                let fast = eval(ITEMS, keys, criteria, &options);
                let ordinary = eval(ITEMS, keys, &ordinary(criteria), &options);
                assert_eq!(fast.result, ordinary.result, "with {max_steps} steps");
                assert_eq!(fast.stats, ordinary.stats, "with {max_steps} steps");
                assert_eq!(fast.result.starts_with("error: "), max_steps < steps);
            }
        }
    }
}
