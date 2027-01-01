plugins {
    id("com.android.application")
    kotlin("plugin.compose")
}

android {
    namespace = "remote.agentic.m0"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    defaultConfig {
        applicationId = "remote.agentic.m0"
        minSdk = 29
        targetSdk = 37
    }
}

dependencies {
    implementation(project(":shared"))
    implementation("androidx.activity:activity-compose:1.13.1")
}
