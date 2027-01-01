import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    id("com.android.kotlin.multiplatform.library")
    kotlin("multiplatform")
    kotlin("plugin.compose")
    kotlin("plugin.serialization")
    id("org.jetbrains.compose")
}

kotlin {
    android {
        namespace = "remote.agentic.shared"
        compileSdk { version = release(37) { minorApiLevel = 2 } }
        minSdk = 29
        androidResources.enable = true
    }
    jvm()
    @OptIn(org.jetbrains.kotlin.gradle.ExperimentalWasmDsl::class)
    wasmJs {
        browser {
            commonWebpackConfig {
                outputFileName = "app.js"
                devtool = "source-map" // The host's security policy refuses the usual eval.
            }
        }
        binaries.executable()
    }
    sourceSets {
        commonMain.dependencies {
            api("org.jetbrains.compose.material3:material3:1.13.0")
            api("org.jetbrains.compose.foundation:foundation:1.13.0")
            implementation("org.jetbrains.compose.components:components-resources:1.13.0")
            implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.13.0")
            implementation("io.ktor:ktor-client-core:3.6.3")
            implementation("io.ktor:ktor-client-websockets:3.6.3")
        }
        commonTest.dependencies { implementation(kotlin("test")) }
        jvmMain.dependencies {
            implementation(compose.desktop.currentOs)
            implementation("io.ktor:ktor-client-okhttp:3.6.3")
            implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.11.0")
        }
        androidMain.dependencies {
            implementation("io.ktor:ktor-client-okhttp:3.6.3")
            implementation("androidx.activity:activity-compose:1.13.1")
        }
        wasmJsMain.dependencies {
            implementation("io.ktor:ktor-client-js:3.6.3")
            implementation("org.jetbrains.kotlinx:kotlinx-browser:0.5.0")
        }
    }
}

compose.resources { packageOfResClass = "remote.agentic.res" }
compose.desktop.application {
    mainClass = "MainKt"
    nativeDistributions {
        targetFormats(TargetFormat.Deb, TargetFormat.Msi)
        packageName = "AgenticRemote"
        packageVersion = "1.0.0"
        description = "Direct Claude Code on your computer from another device"
        licenseFile = rootProject.file("../LICENSE")
    }
}
