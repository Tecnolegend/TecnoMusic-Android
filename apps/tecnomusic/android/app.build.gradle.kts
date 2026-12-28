// TecnoMusic's app module. Replaces the one dx generates (`cargo xtask android`).
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Release signing comes from a properties file that is never committed:
// TECNO_SIGNING_PROPERTIES=/path/to/signing.properties with
// storeFile, storePassword, keyAlias, keyPassword.
val signing = System.getenv("TECNO_SIGNING_PROPERTIES")
    ?.let { file(it) }
    ?.takeIf { it.isFile }
    ?.let { f -> Properties().apply { f.inputStream().use { load(it) } } }

val tecnoVersionName = System.getenv("TECNO_VERSION_NAME") ?: "0.1.0"
val tecnoVersionCode = (System.getenv("TECNO_VERSION_CODE") ?: "1").toInt()
val abiCodes = mapOf("arm64-v8a" to 2, "x86_64" to 4)
val abis = (System.getenv("TECNO_ABIS") ?: "arm64-v8a,x86_64").split(",").filter { it in abiCodes }

// Discord's Social SDK, when the build has it (see `cargo xtask android`).
val discordSdk = System.getenv("TECNO_DISCORD_SDK")?.takeIf { it.isNotEmpty() }?.let { file(it) }?.takeIf { it.isFile }
val discordAppId = if (discordSdk != null) System.getenv("TECNO_DISCORD_APP_ID") ?: "0" else "0"

android {
    namespace = "com.tecnolegend.tecnomusic"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.tecnolegend.tecnomusic"
        minSdk = 30
        targetSdk = 36
        versionCode = tecnoVersionCode
        versionName = tecnoVersionName
        buildConfigField("long", "DISCORD_APP_ID", "${discordAppId}L")
    }
    signingConfigs {
        if (signing != null) {
            create("release") {
                storeFile = file(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }
    buildTypes {
        getByName("debug") {
            isDebuggable = true
            isMinifyEnabled = false
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
                "src/main/kotlin/dev/dioxus/main/proguard-wry.pro",
                "tecnomusic.pro",
            )
            signingConfig = signingConfigs.findByName("release")
        }
    }
    splits {
        abi {
            isEnable = true
            reset()
            include(*abis.toTypedArray())
            isUniversalApk = true
        }
    }
    packaging {
        // Stored uncompressed and 16 KB page-aligned: loaded straight from the APK.
        jniLibs.useLegacyPackaging = false
        // Discord's SDK also brings 32-bit libraries, which TecnoMusic is not built for.
        jniLibs.excludes += listOf("lib/armeabi-v7a/**", "lib/x86/**")
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        buildConfig = true
    }
    sourceSets {
        getByName("main") {
            java.srcDirs("src/main/kotlin", "src/main/java")
        }
    }
    lint {
        checkReleaseBuilds = false
    }
}

// Per-ABI APKs get distinct version codes (universal keeps the base one) so
// an ABI build always upgrades over the universal one.
androidComponents {
    onVariants { variant ->
        variant.outputs.forEach { output ->
            val abi = output.filters
                .find { it.filterType == com.android.build.api.variant.FilterConfiguration.FilterType.ABI }
                ?.identifier
            val code = abiCodes[abi]
            if (code != null) {
                output.versionCode.set(tecnoVersionCode * 10 + code)
            } else {
                output.versionCode.set(tecnoVersionCode * 10)
            }
        }
    }
}

dependencies {
    discordSdk?.let { implementation(files(it)) }
    implementation("androidx.webkit:webkit:1.13.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("androidx.core:core-ktx:1.16.0")
}
