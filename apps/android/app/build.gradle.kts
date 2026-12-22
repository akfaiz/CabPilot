plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.license.report)
}

// Third-party license report for what ships in the release APK.
// `./gradlew :app:generateLicenseReport --no-configuration-cache` writes app/build/reports/dependency-license;
// `./gradlew :app:checkLicense --no-configuration-cache` fails on a license that is not in
// allowed-licenses.json. The plugin is not configuration-cache compatible, hence the flag.
licenseReport {
    configurations = arrayOf("releaseRuntimeClasspath")
    allowedLicensesFile = file("allowed-licenses.json")
    filters = arrayOf(com.github.jk1.license.filter.LicenseBundleNormalizer())
    renderers = arrayOf(
        com.github.jk1.license.render.InventoryMarkdownReportRenderer(),
        com.github.jk1.license.render.JsonReportRenderer(),
    )
}

// Set by scripts/build-android.ps1: `-Pcabpilot.abi=arm64-v8a` packages only that ABI's native libraries
// (MapLibre is most of the APK). Without it the APK holds all four, and runs anywhere.
val onlyAbi = providers.gradleProperty("cabpilot.abi").orNull

// Release signing comes from the environment, never from the repository. Without CABPILOT_KEYSTORE the
// release APK is built unsigned, which Android will not install.
val releaseKeystore = providers.environmentVariable("CABPILOT_KEYSTORE").orNull

android {
    namespace = "com.akfaiz.cabpilot"
    compileSdk {
        // Compose 1.13 needs the 37.2 platform to compile; behavior still targets API 37 below.
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "com.akfaiz.cabpilot"
        // Android 8: the oldest release that still gets TLS 1.2 by default and java.util.Base64.
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        if (onlyAbi != null) ndk { abiFilters += onlyAbi }
    }

    // The voice may speak the device's language or, without a voice for it, English (Voice.kt): both
    // languages must stay in the bundle, not be split off by the device's language.
    bundle {
        language {
            enableSplit = false
        }
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = providers.environmentVariable("CABPILOT_KEYSTORE_PASSWORD").orNull
                keyAlias = providers.environmentVariable("CABPILOT_KEY_ALIAS").orNull
                keyPassword = providers.environmentVariable("CABPILOT_KEY_PASSWORD").orNull
            }
        }
    }

    buildTypes {
        release {
            if (releaseKeystore != null) signingConfig = signingConfigs.getByName("release")
            optimization {
                enable = true
                packageScope = setOf("androidx.**", "kotlin.**", "kotlinx.**")
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    testOptions {
        // The characterization tests build the real view models, which ask Android for services (NsdManager) in their
        // constructors. On the JVM those calls return null instead of throwing "not mocked".
        unitTests.isReturnDefaultValues = true
    }
    lint {
        warningsAsErrors = true
        abortOnError = true
        // The ABI filter above exists only for scripts/build-android.ps1's single-architecture builds, and lint
        // cannot see that it is off by default. A normal build packages all four ABIs, x86_64 included.
        disable += "ChromeOsAbiSupport"
    }
}

dependencies {
    implementation(project(":core"))
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.compose.foundation)
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.zxing.core)
    implementation(libs.kotlinx.coroutines.android)
    // Vector map renderer (BSD-2-Clause). Spike S6: only the debug spike activity uses it so far.
    implementation(libs.maplibre.android)
    debugImplementation(libs.androidx.compose.ui.tooling)
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    // The local TLS server that stands in for the PC, and the map package fixture, shared with :core's tests.
    testImplementation(testFixtures(project(":core")))
}
