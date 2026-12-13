package de.ralsr.lina;

import java.util.Objects;

/** The Lina source of a module a {@link LinaModuleResolver} found. */
public record LinaModule(String source) {
    public LinaModule {
        Objects.requireNonNull(source, "source");
    }

    /** The module with this source. */
    public static LinaModule of(String source) {
        return new LinaModule(source);
    }
}
