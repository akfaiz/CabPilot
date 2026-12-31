import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult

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

/**
 * Packs what the licenses screen shows: licenses.json with the modules this build really holds, and the texts it
 * names. A module that no entry covers, or an entry that covers none, fails the build, so the list cannot go stale.
 */
abstract class LicenseAssets : DefaultTask() {
    @get:Input abstract val rootComponent: Property<ResolvedComponentResult>
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val definition: RegularFileProperty
    /** The repository: the texts are named from here. Only the named files are read, and they are inputs through [texts]. */
    @get:Internal abstract val repository: DirectoryProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val texts: ConfigurableFileCollection
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction
    fun pack() {
        val found = sortedMapOf<String, String>()
        val seen = mutableSetOf<ResolvedComponentResult>()
        val waiting = ArrayDeque(listOf(rootComponent.get()))
        while (waiting.isNotEmpty()) {
            val component = waiting.removeFirst()
            if (!seen.add(component)) continue
            (component.id as? ModuleComponentIdentifier)?.let { found["${it.group}:${it.module}"] = it.version }
            component.dependencies.filterIsInstance<ResolvedDependencyResult>().forEach { waiting += it.selected }
        }
        // A list of versions is not shipped, and the platform half of a multiplatform library is the library.
        val modules = found.filterKeys { name ->
            !name.endsWith("-bom") && listOf("-jvm", "-android").none { name.endsWith(it) && name.removeSuffix(it) in found }
        }

        val folder = output.get().asFile.resolve("licenses").apply { deleteRecursively(); mkdirs() }
        val left = modules.keys.toMutableSet()
        @Suppress("UNCHECKED_CAST")
        val entries = (JsonSlurper().parse(definition.get().asFile) as List<Map<String, Any>>).map { entry ->
            val patterns = (entry["modules"] as List<String>?).orEmpty()
            val covered = modules.filterKeys { name -> patterns.any { if (it.endsWith("*")) name.startsWith(it.dropLast(1)) else name == it } }
            if (patterns.isNotEmpty() && covered.isEmpty()) throw GradleException("licenses.json: nothing in the app is covered by ${entry["name"]}")
            left -= covered.keys
            val files = (entry["texts"] as List<String>).map { path ->
                val source = repository.get().asFile.resolve(path)
                val name = source.name.removeSuffix(".txt") + ".txt"
                source.copyTo(folder.resolve(name), overwrite = true)
                name
            }
            mapOf("name" to entry["name"], "license" to entry["license"], "modules" to covered.map { "${it.key} ${it.value}" }, "texts" to files)
        }
        if (left.isNotEmpty()) throw GradleException("licenses.json: no entry covers ${left.joinToString()}. Add its license (docs/licenses/README.md).")
        folder.resolve("index.json").writeText(JsonOutput.toJson(entries))
    }
}

androidComponents {
    onVariants { variant ->
        val task = tasks.register<LicenseAssets>("pack${variant.name.replaceFirstChar(Char::uppercase)}Licenses") {
            rootComponent.set(variant.runtimeConfiguration.incoming.resolutionResult.rootComponent)
            definition.set(layout.projectDirectory.file("licenses.json"))
            val root = rootProject.layout.projectDirectory.dir("../..")
            repository.set(root)
            texts.from(root.file("LICENSE"), root.dir("docs/licenses/texts"), fileTree("src/main/assets") { include("**/LICENSE-*") })
        }
        variant.sources.assets?.addGeneratedSourceDirectory(task, LicenseAssets::output)
    }
}

// Set by scripts/build-android.ps1: `-Pcabpilot.abi=arm64-v8a` packages only that ABI's native libraries
// (MapLibre is most of the APK). Without it the APK holds all four, and runs anywhere.
val onlyAbi = providers.gradleProperty("cabpilot.abi").orNull

// Release signing comes from the environment, never from the repository. Without CABPILOT_KEYSTORE the
// release APK is built unsigned, which Android will not install.
val releaseKeystore = providers.environmentVariable("CABPILOT_KEYSTORE").orNull

// One version for the desktop app, the plugin and this app: the one in the workspace's Cargo.toml.
val cabpilotVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../../Cargo.toml")).asText.map { manifest ->
    Regex("(?m)^version\\s*=\\s*\"([^\"]+)\"").find(manifest)?.groupValues?.get(1) ?: throw GradleException("Cargo.toml has no version")
}.get()

/**
 * Android installs an update only if its code is not lower: 0.1.0-beta.2 is 10032, 0.1.0 is 10099, 0.1.1 is 10199.
 * scripts/set-version.ps1 has the same rule for what a version may be.
 */
fun versionCodeOf(version: String): Int {
    val parts = Regex("(\\d{1,3})\\.(\\d{1,2})\\.(\\d{1,2})(?:-(alpha|beta|rc)\\.([1-9]|1\\d|2\\d))?").matchEntire(version)?.groupValues
        ?: throw GradleException("Cargo.toml: no version code can be made from $version")
    val stage = when (parts[4]) {
        "alpha" -> parts[5].toInt()
        "beta" -> 30 + parts[5].toInt()
        "rc" -> 60 + parts[5].toInt()
        else -> 99
    }
    return parts[1].toInt() * 1_000_000 + parts[2].toInt() * 10_000 + parts[3].toInt() * 100 + stage
}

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
        versionCode = versionCodeOf(cabpilotVersion)
        versionName = cabpilotVersion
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
    packaging {
        // Compressed in the APK, which halves the download: the map renderer is in it twice. Android unpacks them on install.
        jniLibs.useLegacyPackaging = true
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
    // Vector map renderer (BSD-2-Clause), with both of its engines: OpenGL ES is for devices without Vulkan, where the
    // plain `android-sdk` crashes.
    implementation(libs.maplibre.android)
    debugImplementation(libs.androidx.compose.ui.tooling)
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    // The local TLS server that stands in for the PC, and the map package fixture, shared with :core's tests.
    testImplementation(testFixtures(project(":core")))
}
