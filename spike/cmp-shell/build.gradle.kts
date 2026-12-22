import org.jetbrains.compose.desktop.application.dsl.AotMode
import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    kotlin("jvm") version "2.4.21"
    id("org.jetbrains.compose") version "1.13.0"
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21"
}

group = "kordwin.spike"
version = "0.1.0"

dependencies {
    implementation(compose.desktop.currentOs)
    implementation(compose.runtime)
    implementation(compose.foundation)
    implementation(compose.animation)
    implementation(compose.ui)
    // Explicit lock: Material 3 Expressive 1.13.0 (Jetpack Material3 1.5.0 based)
    implementation("org.jetbrains.compose.material3:material3:1.13.0")
}

kotlin {
    jvmToolchain(25)
}

compose.desktop {
    application {
        mainClass = "kordwin.spike.MainKt"
        jvmArgs += listOf("-Dfile.encoding=UTF-8", "-Xmx256m")
        nativeDistributions {
            targetFormats(TargetFormat.Msi, TargetFormat.Exe)
            packageName = "KordwinCmpSpike"
            packageVersion = "0.1.0"
            description = "Kordwin Compose Multiplatform Material3 Expressive shell spike"
            vendor = "Kordwin"
            // Default jlink set is java.base, java.desktop, java.logging, jdk.crypto.ec.
            // Add only what the shell needs; stripJreFonts stays at its default (true).
            modules("java.prefs", "jdk.unsupported")
            windows {
                menuGroup = "Kordwin"
                upgradeUuid = "0e4f6f0e-3a70-4d0e-9d6e-6b6a0f0f7a11"
                shortcut = true
                dirChooser = true
                perUserInstall = true
            }
        }
        buildTypes {
            release {
                // Isolate the AOT on/off comparison: release build type otherwise enables ProGuard.
                proguard {
                    isEnabled = false
                }
                aot {
                    mode = if (providers.gradleProperty("spikeAot").orNull == "off") {
                        AotMode.None
                    } else {
                        AotMode.AotPrebuild
                    }
                    logging = true
                }
            }
        }
    }
}
