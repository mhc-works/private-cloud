plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

kotlin { jvmToolchain(17) }

// The keystore for the release package is never in the repo. The CI writes it from a GitHub secret to a file and names it
// in environment variables (.github/workflows/android.yml and release.yml; guide: deploy/README.md). Without them the
// release package is unsigned; the debug package has the debug signature of the machine. Android gives passkeys only to
// an App whose signature the Core knows (CORE_ANDROID_CERTIFICATE_FINGERPRINTS).
val releaseKeystore = providers.environmentVariable("ANDROID_KEYSTORE_FILE").orNull?.takeIf { it.isNotBlank() }

// The default address of the Core is private and therefore not in Git; how to set it: android/AGENTS.md.
// Without a value the App starts with an empty address and asks for one.
val coreDefaultAddress = providers.gradleProperty("coreDefaultAddress").orNull.orEmpty().trim()
require(Regex("""([A-Za-z0-9.-]+(:[0-9]{1,5})?)?""").matches(coreDefaultAddress)) {
    "coreDefaultAddress must be a host with an optional port, for example core.example.org"
}

android {
    namespace = "mhc.privatecloud"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.mhc_works.privatecloud"
        // Android 16 and newer: the Credential Manager for passkeys is part of the system.
        minSdk = 36
        targetSdk = 36
        // The release workflow sets both properties for Google Play. Without them the run number of the CI counts.
        versionCode = providers.gradleProperty("releaseVersionCode")
            .orElse(providers.environmentVariable("GITHUB_RUN_NUMBER")).orNull?.toInt() ?: 1
        versionName = providers.gradleProperty("releaseVersionName").orNull ?: "0.1.0"

        buildConfigField("String", "CORE_DEFAULT_ADDRESS", "\"$coreDefaultAddress\"")
        // Links the App to the domain of the passkeys (manifest, asset_statements); the Core serves the other side.
        val assetStatements =
            if (coreDefaultAddress.isEmpty()) "[]" else """[{\"include\": \"https://$coreDefaultAddress/.well-known/assetlinks.json\"}]"""
        resValue("string", "asset_statements", assetStatements)
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = providers.environmentVariable("ANDROID_KEYSTORE_PASSWORD").orNull
                keyAlias = "privatecloud" // as in the keytool command in deploy/README.md
                keyPassword = storePassword // PKCS12, the format of keytool, has one password for both
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    buildFeatures {
        buildConfig = true
        compose = true
        resValues = true
    }

    androidResources {
        // Offers the languages of res/ in the per-app language setting; res/resources.properties names the default.
        generateLocaleConfig = true
        // Without this filter the libraries add languages for which the App has no texts.
        localeFilters += listOf("en", "de")
    }

    lint {
        fatal += listOf("MissingTranslation", "ExtraTranslation")
    }
}

// A missing or extra translation breaks every build of a package: lintVital checks only release packages by itself.
tasks.matching { it.name == "packageDebug" }.configureEach { dependsOn("lintDebug") }

dependencies {
    implementation(project(":logic"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.credentials)
}
