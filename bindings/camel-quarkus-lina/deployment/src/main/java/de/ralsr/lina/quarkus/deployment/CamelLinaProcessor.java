package de.ralsr.lina.quarkus.deployment;

import de.ralsr.lina.quarkus.LinaProducers;
import io.quarkus.arc.deployment.AdditionalBeanBuildItem;
import io.quarkus.deployment.annotations.BuildStep;
import io.quarkus.deployment.builditem.FeatureBuildItem;
import io.quarkus.deployment.builditem.IndexDependencyBuildItem;

/**
 * The Camel half: the {@code lina} component on the engine of
 * {@code quarkus-lina}, whose build steps (script compilation, native
 * setup, metrics, health) this extension builds on.
 */
class CamelLinaProcessor {
    static final String FEATURE = "camel-lina";

    @BuildStep
    FeatureBuildItem feature() {
        return new FeatureBuildItem(FEATURE);
    }

    @BuildStep
    AdditionalBeanBuildItem producers() {
        return AdditionalBeanBuildItem.unremovableOf(LinaProducers.class);
    }

    /** Camel Quarkus discovers the component and language services in indexed archives. */
    @BuildStep
    IndexDependencyBuildItem indexCamelLina() {
        return new IndexDependencyBuildItem("de.ralsr.lina", "camel-lina");
    }
}
