import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val nierVersion = File(rootDir.parentFile, "VERSION").readText().trim()
val verParts = nierVersion.split(".").mapNotNull { it.toIntOrNull() }
val nierVersionCode = (verParts.getOrElse(0) { 0 } * 10000) +
    (verParts.getOrElse(1) { 1 } * 100) +
    verParts.getOrElse(2) { 0 }

android {
    namespace = "tv.niertv.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "tv.niertv.app"
        minSdk = 24
        targetSdk = 35
        versionCode = nierVersionCode.coerceAtLeast(1)
        versionName = nierVersion

        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }

    sourceSets {
        getByName("main") {
            assets.srcDirs("src/main/assets", "../../assets")
        }
    }

    signingConfigs {
        create("release") {
            val ksPath = System.getenv("NIERTV_KEYSTORE")
            if (!ksPath.isNullOrBlank() && File(ksPath).isFile) {
                storeFile = File(ksPath)
                storePassword = System.getenv("NIERTV_KEYSTORE_PASS") ?: ""
                keyAlias = System.getenv("NIERTV_KEY_ALIAS") ?: "niertv"
                keyPassword = System.getenv("NIERTV_KEY_PASS") ?: ""
            } else {
                initWith(getByName("debug"))
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        buildConfig = true
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    implementation("androidx.media3:media3-exoplayer:1.5.1")
    implementation("androidx.media3:media3-exoplayer-hls:1.5.1")
    implementation("androidx.media3:media3-exoplayer-dash:1.5.1")
    implementation("androidx.media3:media3-datasource:1.5.1")
    implementation("androidx.media3:media3-common:1.5.1")
}
