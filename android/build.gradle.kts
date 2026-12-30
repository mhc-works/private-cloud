plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.android) apply false
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.serialization) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.ksp) apply false
    alias(libs.plugins.openapi.generator) apply false
}

// Checks the format of the Kotlin code (rules: .editorconfig); with -Pformat it corrects it. Deliberately without a Gradle
// plugin: that would also run in the build that signs the release package.
val ktlint by configurations.creating
dependencies { ktlint(variantOf(libs.ktlint) { classifier("all") }) { isTransitive = false } }

tasks.register<JavaExec>("ktlint") {
    classpath = ktlint
    mainClass = "com.pinterest.ktlint.Main"
    // ktlint uses the Kotlin compiler, which needs this on newer JDKs.
    jvmArgs("--add-opens=java.base/java.lang=ALL-UNNAMED")
    if (providers.gradleProperty("format").isPresent) args("--format")
    args("**/*.kt", "**/*.kts", "!**/build/**", "!**/src/generated/**")
}
