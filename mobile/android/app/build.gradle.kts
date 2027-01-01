import java.util.Base64
import java.util.Properties

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// `flutter build apk --dart-define=GOOGLE=false` leaves Google Drive and every Google library
// out, for F-Droid and phones without Google. Flutter passes its defines on as base64. Use
// scripts/build-android.sh for that build: two plugins need replacing as well.
val google = providers.gradleProperty("dart-defines").orNull.orEmpty()
    .split(",")
    .none { it.isNotEmpty() && String(Base64.getDecoder().decode(it)) == "GOOGLE=false" }

dependencies {
    implementation("com.dropbox.core:dropbox-android-sdk:7.0.0")
    if (google) implementation("com.google.android.gms:play-services-auth:21.6.0")
}

// Stops the build if a plugin brings one back.
if (!google) {
    val closedSource = setOf(
        "com.google.android.datatransport",
        "com.google.android.gms",
        "com.google.android.odml",
        "com.google.android.play",
        "com.google.firebase",
        "com.google.mlkit",
    )
    configurations.configureEach {
        if (name.endsWith("RuntimeClasspath")) {
            resolutionStrategy.eachDependency {
                if (requested.group in closedSource) {
                    throw GradleException(
                        "${requested.group}:${requested.name} is a Google library, " +
                            "but this build has GOOGLE=false. Use scripts/build-android.sh no-google."
                    )
                }
            }
        }
    }
}

// Release signing: android/key.properties (never committed) names the upload keystore with
// storeFile, storePassword, keyAlias and keyPassword. The release workflow writes it from
// repository secrets. Without it, release builds fall back to the debug key so
// `flutter run --release` still works locally.
val releaseKeys = Properties().apply {
    val file = rootProject.file("key.properties")
    if (file.isFile) file.inputStream().use { load(it) }
}

android {
    namespace = "com.jollyant.jollybudget"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    sourceSets.getByName("main").java.srcDir(
        if (google) "src/google/kotlin" else "src/noGoogle/kotlin"
    )

    // A list of the libraries used, encrypted for Google Play. F-Droid doesn't accept it.
    dependenciesInfo {
        includeInApk = google
        includeInBundle = google
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "com.jollyant.jollybudget"
        manifestPlaceholders["dropboxAppKey"] = "e0lm9kguxkvgu86"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        if (releaseKeys.containsKey("storeFile")) {
            create("release") {
                storeFile = rootProject.file(releaseKeys.getProperty("storeFile"))
                storePassword = releaseKeys.getProperty("storePassword")
                keyAlias = releaseKeys.getProperty("keyAlias")
                keyPassword = releaseKeys.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

abstract class BuildBudgetReader : Exec() {
    @get:OutputDirectory
    abstract val libraries: DirectoryProperty
}
val budgetReaderPlatforms = providers.gradleProperty("target-platform")
    .orElse("android-arm,android-arm64,android-x64")
val androidNdk = androidComponents.sdkComponents.ndkDirectory

val buildBudgetReader by tasks.registering(BuildBudgetReader::class) {
    val repository = rootProject.layout.projectDirectory.dir("../..")
    val script = rootProject.layout.projectDirectory.file("build-budget-reader.sh")
    inputs.file(script)
    inputs.files(repository.file("Cargo.toml"), repository.file("Cargo.lock"))
    inputs.dir(repository.dir("crates"))
    inputs.property("platforms", budgetReaderPlatforms)
    libraries.set(layout.buildDirectory.dir("budget-reader/jniLibs"))
    doFirst {
        val output = libraries.get().asFile
        output.deleteRecursively()
        commandLine("bash", script.asFile.absolutePath,
            androidNdk.get().asFile.absolutePath, output.absolutePath,
            budgetReaderPlatforms.get())
    }
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildBudgetReader, BuildBudgetReader::libraries)
}
