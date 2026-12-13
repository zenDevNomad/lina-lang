package de.ralsr.lina.camel.language;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.camel.LinaBinding;
import de.ralsr.lina.camel.LinaComponent;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.apache.camel.Expression;
import org.apache.camel.Predicate;
import org.apache.camel.Service;
import org.apache.camel.spi.annotations.Language;
import org.apache.camel.support.LanguageSupport;

/**
 * The {@code lina} language: a Lina script as a Camel expression
 * or predicate, for example {@code .transform().language("lina", "%lina 0.1\n---\npayload.order")}
 * or {@code .filter().language("lina", "resource:classpath:is-vip.lina")}.
 *
 * <p>Inputs are bound as by the {@code lina:} component, and the language
 * uses that component's engine and limits. An expression evaluates to the
 * script's output: Java objects for {@code application/java}, a String for
 * text media types, else bytes. A predicate matches when the output is
 * {@code true}. Each distinct script is compiled
 * once, when the route is built.
 */
@Language("lina")
public class LinaLanguage extends LanguageSupport implements Service {

    private final Map<String, LinaScript> scripts = new ConcurrentHashMap<>();
    private volatile LinaRunOptions runOptions;

    @Override
    public Predicate createPredicate(String expression) {
        return createLinaExpression(expression);
    }

    @Override
    public Expression createExpression(String expression) {
        return createLinaExpression(expression);
    }

    public LinaExpression createLinaExpression(String expression) {
        String source = loadResource(expression);
        LinaRunOptions options = runOptions();
        LinaScript script = scripts.computeIfAbsent(source,
                text -> LinaPrograms.loadOrCompile(engine(), text, "<lina expression>", options.limits()));
        return new LinaExpression(script, LinaBinding.defaults(), options);
    }

    private LinaComponent component() {
        return getCamelContext().getComponent("lina", LinaComponent.class);
    }

    public LinaEngine engine() {
        return component().engine();
    }

    /** The options set with {@link #setRunOptions}, else the {@code lina} component's. */
    public LinaRunOptions runOptions() {
        LinaRunOptions options = runOptions;
        if (options == null) {
            options = component().effectiveRunOptions();
        }
        return options;
    }

    public void setRunOptions(LinaRunOptions runOptions) {
        this.runOptions = runOptions;
    }

    @Override
    public void start() {}

    @Override
    public void stop() {
        scripts.values().forEach(LinaScript::close);
        scripts.clear();
    }
}
