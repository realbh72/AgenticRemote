plugins {
    id("com.android.application")
    kotlin("plugin.compose")
}

android {
    namespace = "remote.agentic.app"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    defaultConfig {
        applicationId = "remote.agentic.app"
        minSdk = 29
        targetSdk = 37
        versionCode = 2
        versionName = providers.gradleProperty("appVersion").getOrElse("dev")
    }
    packaging.resources.excludes += "META-INF/{AL2.0,LGPL2.1,INDEX.LIST,*.md}"
}

dependencies {
    implementation(project(":shared"))
    implementation("androidx.activity:activity-compose:1.13.1")
}
