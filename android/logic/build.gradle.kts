import groovy.json.JsonSlurper

plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
}

kotlin { jvmToolchain(17) }

dependencies {
    api(project(":api"))
    api(libs.room.runtime)
    ksp(libs.room.compiler)
    implementation(libs.coroutines.core)

    testImplementation(kotlin("test"))
    testImplementation(libs.sqlite.bundled)
    testImplementation(libs.okhttp.mockwebserver)
    testImplementation(libs.coroutines.test)
}

// The history of the database schema, for the migrations of later versions.
ksp { arg("room.schemaLocation", layout.projectDirectory.dir("schemas").asFile.path) }

// Needs a running Core: scripts/two-devices-test.sh starts it.
val twoDevicesTests = "mhc.privatecloud.logic.TwoDevicesTest"
tasks.test {
    useJUnit()
    filter { excludeTestsMatching(twoDevicesTests) }
}
tasks.register<Test>("twoDevicesTest") {
    testClassesDirs = sourceSets.test.get().output.classesDirs
    classpath = sourceSets.test.get().runtimeClasspath
    useJUnit()
    filter { includeTestsMatching(twoDevicesTests) }
    outputs.upToDateWhen { false } // the Core is no input that Gradle knows
}

// Design tokens from the contract (ADR 0006): ../../vertrag/design-tokens.json (DTCG) -> DesignTokens.kt.
// Generate: scripts/tokens.sh; check that the file is up to date: scripts/tokens.sh --check (task checkTokens).
val tokensFile = rootProject.layout.projectDirectory.file("../vertrag/design-tokens.json")
val tokensSourceFile = layout.projectDirectory.file("src/generated/kotlin/mhc/privatecloud/logic/DesignTokens.kt")

fun constantName(name: String) = name.replace(Regex("([a-z0-9])([A-Z])"), "$1_$2").uppercase()

fun tokensSource(json: File): String {
    @Suppress("UNCHECKED_CAST")
    val root = JsonSlurper().parse(json) as Map<String, Any>

    @Suppress("UNCHECKED_CAST")
    fun group(name: String): Map<String, Map<String, Any>> =
        (root[name] as Map<String, Any>).filterKeys { !it.startsWith("$") } as Map<String, Map<String, Any>>

    fun color(value: Any): String {
        val hex = (value as String).removePrefix("#")
        require(hex.length == 6) { "Color $value is not #RRGGBB" }
        return "0xFF${hex.uppercase()}L"
    }

    val source = StringBuilder()
    source.appendLine("// Generated from vertrag/design-tokens.json (android/scripts/tokens.sh). Do not edit.")
    source.appendLine("package mhc.privatecloud.logic")
    source.appendLine()
    source.appendLine("/** Base tokens of the Superapp (ADR 0006). Colors as 0xAARRGGBB. */")
    source.appendLine("object DesignTokens {")
    for ((mode, colors) in group("color")) {
        source.appendLine("    object ${mode.replaceFirstChar { it.uppercase() }} {")
        for ((name, token) in colors) {
            source.appendLine("        const val ${constantName(name)} = ${color((token as Map<*, *>)["\$value"]!!)}")
        }
        source.appendLine("    }")
    }
    for ((name, token) in group("font")) {
        val value = (token as Map<*, *>)["\$value"]!!
        val literal = if (value is String) "\"$value\"" else "$value"
        source.appendLine("    const val FONT_${constantName(name)} = $literal")
    }
    source.appendLine("}")
    return source.toString()
}

tasks.register("generateTokens") {
    inputs.file(tokensFile)
    outputs.file(tokensSourceFile)
    doLast {
        tokensSourceFile.asFile.parentFile.mkdirs()
        tokensSourceFile.asFile.writeText(tokensSource(tokensFile.asFile))
    }
}

tasks.register("checkTokens") {
    inputs.file(tokensFile)
    inputs.file(tokensSourceFile)
    doLast {
        if (!tokensSourceFile.asFile.exists() || tokensSourceFile.asFile.readText() != tokensSource(tokensFile.asFile)) {
            throw GradleException("DesignTokens.kt is not generated from vertrag/design-tokens.json; run android/scripts/tokens.sh")
        }
    }
}

tasks.named("check") { dependsOn("checkTokens") }
tasks.matching { it.name == "compileKotlin" || it.name == "kotlinSourcesJar" }.configureEach { mustRunAfter("generateTokens") }
sourceSets.main { kotlin.srcDir("src/generated/kotlin") }
