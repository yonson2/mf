import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The Google TV Streamer only accepts 32-bit ARM. arm64 covers the other TVs and the emulator.
val abis = mapOf(
    "armeabi-v7a" to "armv7-linux-androideabi",
    "arm64-v8a" to "aarch64-linux-android",
)

android {
    namespace = "me.pramos.mf"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "me.pramos.mf"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "2.0.1"
        ndk { abiFilters += abis.keys }
    }

    buildTypes {
        release {
            // Only sideloaded, so the local debug key is enough to install it.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures { compose = true }
}

/** Builds `mf-android` with cargo-ndk and generates its Kotlin bindings. */
abstract class RustBuild @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Input abstract val targets: MapProperty<String, String>
    @get:Input abstract val platform: Property<Int>
    @get:OutputDirectory abstract val jniLibs: DirectoryProperty
    @get:OutputDirectory abstract val bindings: DirectoryProperty

    @TaskAction
    fun build() {
        val abis = targets.get()
        run(
            listOf("cargo", "ndk", "--platform", "${platform.get()}", "-o", "${jniLibs.get()}") +
                abis.keys.flatMap { listOf("-t", it) } +
                listOf("build", "--release", "--lib", "-p", "mf-android"),
        )
        // The copies in `jniLibs` are stripped, so they don't have the UniFFI metadata.
        val library = "target/${abis.values.first()}/release/libmf_android.so"
        run(
            listOf("cargo", "run", "-p", "mf-android", "--bin", "uniffi-bindgen", "--") +
                listOf("generate", library, "--language", "kotlin", "--no-format") +
                listOf("--out-dir", "${bindings.get()}"),
        )
    }

    private fun run(command: List<String>) {
        exec.exec {
            workingDir(workspace)
            environment("ANDROID_NDK_HOME", ndk.get().asFile.path)
            commandLine(command)
        }
    }
}

val rustBuild = tasks.register<RustBuild>("rustBuild") {
    workspace = rootProject.layout.projectDirectory.dir("..")
    ndk = androidComponents.sdkComponents.ndkDirectory
    targets = abis
    platform = 26
    // Cargo knows better than Gradle if there is something to do.
    outputs.upToDateWhen { false }
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(rustBuild, RustBuild::jniLibs)
    variant.sources.kotlin?.addGeneratedSourceDirectory(rustBuild, RustBuild::bindings)
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.tv:tv-material:1.1.0")
    implementation("io.coil-kt.coil3:coil-compose:3.7.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.7.0")
    implementation("dev.jdtech.mpv:libmpv:1.1.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
