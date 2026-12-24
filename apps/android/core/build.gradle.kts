import org.jetbrains.kotlin.gradle.dsl.JvmTarget

// Pure Kotlin on the JVM: protocol types, pairing link, key pinning, the LAN client and the
// connection state machine. No Android classes, so everything here is tested on the JVM,
// including against the real Rust server.
plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
    `java-test-fixtures`
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
        allWarningsAsErrors = true
    }
}

dependencies {
    api(libs.okhttp)
    api(libs.kotlinx.coroutines.core)
    api(libs.kotlinx.serialization.json)
    testImplementation(libs.junit)
    testImplementation(kotlin("test"))
    testImplementation(libs.kotlinx.coroutines.test)
    // Test fixtures: a local TLS server that stands in for the PC, and the map package fixture. :app's tests use them too.
    testFixturesApi(libs.okhttp.mockwebserver)
    testFixturesApi(libs.okhttp.tls)
}

tasks.test {
    // Shared fixtures live next to the protocol docs so Rust and Kotlin read the same files.
    systemProperty("cabpilot.fixtures", rootDir.resolve("../../docs/protocol/fixtures").canonicalPath)
    // Optional: the Rust `serve` example, for the cross-language end-to-end test.
    val serve = if (System.getProperty("os.name").startsWith("Windows")) "serve.exe" else "serve"
    systemProperty("cabpilot.serveExe", rootDir.resolve("../../target/debug/examples/$serve").canonicalPath)
    inputs.dir(rootDir.resolve("../../docs/protocol/fixtures"))
    testLogging {
        events("failed", "skipped")
        showStandardStreams = false
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
}
