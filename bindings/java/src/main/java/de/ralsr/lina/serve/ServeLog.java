package de.ralsr.lina.serve;

import de.ralsr.lina.LinaLogLevel;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * One value a script passed to {@code log}.
 *
 * @param level the level of the log function
 * @param prefix the prefix argument, possibly empty
 * @param text the logged value written as {@code application/lina}
 */
public record ServeLog(LinaLogLevel level, String prefix, String text) {
    public ServeLog {
        Objects.requireNonNull(level, "level");
        prefix = prefix == null ? "" : prefix;
        text = text == null ? "" : text;
    }

    static ServeLog of(Object entry) {
        Map<String, Object> map = Json.object(entry);
        String level = Json.string(map, "level");
        LinaLogLevel parsed = switch (level == null ? "" : level) {
            case "debug" -> LinaLogLevel.DEBUG;
            case "warn" -> LinaLogLevel.WARN;
            case "error" -> LinaLogLevel.ERROR;
            default -> LinaLogLevel.INFO;
        };
        return new ServeLog(parsed, Json.string(map, "prefix"), Json.string(map, "text"));
    }

    static List<ServeLog> list(Object entries) {
        return Json.array(entries).stream().map(ServeLog::of).toList();
    }
}
