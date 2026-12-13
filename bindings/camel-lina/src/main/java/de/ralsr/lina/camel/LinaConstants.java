package de.ralsr.lina.camel;

import org.apache.camel.spi.Metadata;

/** Message headers the {@code lina} component reads. */
public final class LinaConstants {
    private LinaConstants() {}

    @Metadata(description = "A resource URI (such as classpath:other.lina) to use instead of the endpoint's."
            + " Honoured only with allowTemplateFromHeader=true.", javaType = "String")
    public static final String LINA_RESOURCE_URI = "CamelLinaResourceUri";

    @Metadata(description = "The script source to run instead of the endpoint's resource."
            + " Honoured only with allowTemplateFromHeader=true.", javaType = "String")
    public static final String LINA_SCRIPT = "CamelLinaScript";

    /** The default names of the inputs the component binds. */
    public static final String PAYLOAD = "payload";
    public static final String HEADERS = "headers";
    public static final String PROPERTIES = "properties";
    public static final String VARIABLES = "variables";
}
