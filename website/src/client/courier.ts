// Carries values from the input, through the part of the script that handles
// them, to their place in the output.
interface Move { from?: string; via: string; to?: string; refuse?: string }
type Point = { x: number; y: number };

const clamp = (value: number) => Math.min(1,Math.max(0,value));
const ease = (t: number) => t < .5 ? 4*t**3 : 1-(-2*t+2)**3/2;

export function courier(desk: HTMLElement) {
  const route = JSON.parse(desk.dataset.route!) as Move[][];
  const find = (kind: string, id?: string) => id ? desk.querySelector<HTMLElement>(`[data-${kind}="${id}"]`)! : undefined;
  const notes = [...desk.querySelectorAll<HTMLElement>(".log li")];
  const output = desk.querySelector<HTMLElement>(".out pre")!;
  const trips = route.flatMap((moves,step) => moves.map((move,index) => {
    const tag = document.createElement("span");
    tag.className = "courier";
    tag.setAttribute("aria-hidden","true");
    desk.append(tag);
    return { step, index, count: moves.length, tag, last: "",
      from: find("from",move.from), via: find("via",move.via)!, to: find("to",move.to), refuse: find("refuse",move.refuse) };
  }));
  const vias = new Set(trips.map(trip => trip.via));

  function middle(element: HTMLElement, base: DOMRect): Point {
    const box = element.getBoundingClientRect();
    return { x: box.left+box.width/2-base.left, y: box.top+box.height/2-base.top };
  }

  return { deliver(progress: number) {
    const base = desk.getBoundingClientRect();
    const place = clamp(progress)*route.length;
    const busy = new Set<HTMLElement>();
    for (const trip of trips) {
      // Values of one step leave a moment apart and all arrive before the next step.
      const stagger = trip.count > 1 ? .22*trip.index/(trip.count-1) : 0;
      const t = clamp((place-trip.step-.05-stagger)/.68);
      const { tag, from, via, to } = trip;
      const moving = t > 0 && t < 1;
      if (from) from.toggleAttribute("data-sent",t > .03);
      if (to) to.toggleAttribute("data-landed",t >= 1);
      trip.refuse?.toggleAttribute("data-refused",t > .55);
      if (t > .28 && t < .72) busy.add(via);
      tag.toggleAttribute("data-moving",moving);
      if (!moving) continue;
      const stop = middle(via,base);
      const start = from ? middle(from,base) : stop;
      const end = to ? middle(to,base) : { x: stop.x, y: stop.y+(trip.refuse ? 74 : 0) };
      const inbound = t < .5;
      const u = ease(inbound ? t*2 : t*2-1);
      const [a,b] = inbound ? [start,stop] : [stop,end];
      const lift = Math.min(90,Math.abs(b.x-a.x)*.3)*(inbound ? 1 : -1);
      const x = a.x+(b.x-a.x)*u;
      const y = a.y+(b.y-a.y)*u-Math.sin(u*Math.PI)*lift;
      const text = (inbound ? from ?? via : to ?? from ?? via).textContent!;
      if (text !== trip.last) tag.textContent = trip.last = text;
      const squeeze = 1-.3*Math.exp(-(((t-.5)/.09)**2));
      const fade = Math.min(1,t*14,from ? 1 : Math.max(0,(t-.42)*12),to ? 1 : (1-t)*3.2);
      tag.style.transform = `translate(${x.toFixed(1)}px,${y.toFixed(1)}px) translate(-50%,-50%) rotate(${(Math.sin(u*Math.PI)*(inbound ? -7 : 7)).toFixed(1)}deg) scale(${squeeze.toFixed(3)})`;
      tag.style.opacity = fade.toFixed(2);
    }
    for (const via of vias) via.toggleAttribute("data-busy",busy.has(via));
    output.style.setProperty("--rest",clamp((place-.35)*2.4).toFixed(2));
    notes.forEach((note,i) => note.toggleAttribute("data-current",i === Math.min(route.length-1,Math.floor(place))));
  } };
}
