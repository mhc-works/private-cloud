plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.openapi.generator)
}

kotlin { jvmToolchain(17) }

// The client is generated from ../../vertrag/openapi.yaml, which the Core generates from its Rust types (ADR 0017).
// Never edit it by hand. Generate: scripts/gen.sh; check that it is up to date: scripts/gen.sh --check.
// scripts/gen.sh copies only kotlin/ to src/generated; the rest of the output is not needed.
val generatorOutput = providers.gradleProperty("generatorOutput").orElse(layout.buildDirectory.dir("generated").get().asFile.path)

openApiGenerate {
    generatorName.set("kotlin")
    inputSpec.set(
        providers.gradleProperty("contractFile").orElse(rootProject.layout.projectDirectory.file("../vertrag/openapi.yaml").asFile.path),
    )
    outputDir.set(generatorOutput)
    packageName.set("mhc.privatecloud.api")
    apiPackage.set("mhc.privatecloud.api.apis")
    modelPackage.set("mhc.privatecloud.api.models")
    library.set("jvm-okhttp4")
    generateApiDocumentation.set(false)
    generateModelDocumentation.set(false)
    generateApiTests.set(false)
    generateModelTests.set(false)
    skipOperationExample.set(true)
    globalProperties.set(mapOf("apis" to "", "models" to "", "supportingFiles" to ""))
    configOptions.set(
        mapOf(
            "serializationLibrary" to "kotlinx_serialization",
            "enumPropertyNaming" to "UPPERCASE",
            "sourceFolder" to "kotlin",
            "omitGradleWrapper" to "true",
        ),
    )
}

// The client of the Web App, from the same contract with the same generator: web/scripts/gen.sh.
tasks.register<org.openapitools.generator.gradle.plugin.tasks.GenerateTask>("generateWebClient") {
    generatorName.set("typescript-fetch")
    inputSpec.set(openApiGenerate.inputSpec)
    outputDir.set(generatorOutput)
    globalProperties.set(mapOf("apis" to "", "models" to "", "supportingFiles" to ""))
    typeMappings.set(mapOf("set" to "Array")) // JSON.stringify makes `{}` of a Set
    configOptions.set(
        mapOf(
            "importFileExtension" to ".ts",
            // Without the checks the client passes JSON through unchanged, so the types need the names of the contract.
            "modelPropertyNaming" to "original",
            "stringEnums" to "false",
            "withoutRuntimeChecks" to "true",
        ),
    )
}

sourceSets.main { kotlin.srcDir("src/generated/kotlin") }

dependencies {
    api(libs.okhttp)
    api(libs.serialization.json)
}
