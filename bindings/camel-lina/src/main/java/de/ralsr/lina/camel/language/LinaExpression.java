package de.ralsr.lina.camel.language;

import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.camel.LinaBinding;
import java.nio.charset.StandardCharsets;
import org.apache.camel.Exchange;
import org.apache.camel.RuntimeCamelException;
import org.apache.camel.support.ExpressionSupport;

/** A compiled Lina script used as an expression or predicate. */
public class LinaExpression extends ExpressionSupport {
    private final LinaScript script;
    private final LinaBinding binding;
    private final LinaRunOptions options;

    LinaExpression(LinaScript script, LinaBinding binding, LinaRunOptions options) {
        this.script = script;
        this.binding = binding;
        this.options = options;
    }

    private LinaResult run(Exchange exchange) {
        try {
            return script.run(binding.inputs(exchange, script), options);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            throw new RuntimeCamelException(e);
        }
    }

    @Override
    public <T> T evaluate(Exchange exchange, Class<T> type) {
        LinaResult result = run(exchange);
        Object value = type == byte[].class && !result.isValue() ? result.bytes() : LinaBinding.value(result);
        return exchange.getContext().getTypeConverter().convertTo(type, exchange, value);
    }

    @Override
    public boolean matches(Exchange exchange) {
        LinaResult result = run(exchange);
        if (result.isValue()) {
            return Boolean.TRUE.equals(result.value());
        }
        return new String(result.bytes(), StandardCharsets.UTF_8).strip().equals("true");
    }

    @Override
    protected String assertionFailureMessage(Exchange exchange) {
        return "lina: " + script;
    }

    @Override
    public String toString() {
        return "lina[" + script.outputMediaType() + "]";
    }
}
