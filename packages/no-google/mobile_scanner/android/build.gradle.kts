plugins {
    id("com.android.library")
}

group = "com.jollyant.qrscanner"
version = "1.0"

android {
    namespace = "com.jollyant.qrscanner"
    compileSdk = 36

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        minSdk = 24
    }
}

dependencies {
    // Declares the camera permission too.
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    implementation("androidx.core:core:1.13.1")
}
