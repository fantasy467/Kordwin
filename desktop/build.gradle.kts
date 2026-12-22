import org.jetbrains.compose.desktop.application.dsl.AotMode
import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    kotlin("jvm") version "2.4.21"
    id("org.jetbrains.compose") version "1.13.0"
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21"
}

group = "kordwin.desktop"
version = "0.1.0"

dependencies {
    implementation(compose.desktop.currentOs)
    implementation(compose.runtime)
    implementation(compose.foundation)
    implementation(compose.animation)
    implementation(compose.ui)
    implementation("org.jetbrains.compose.material3:material3:1.13.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.10.0")
    implementation("androidx.annotation:annotation:1.9.1")
    implementation("com.google.errorprone:error_prone_annotations:2.36.0")
    implementation("net.java.dev.jna:jna:5.17.0")
    implementation("net.java.dev.jna:jna-platform:5.17.0")
    testImplementation(kotlin("test"))
}

kotlin {
    jvmToolchain(25)
}

tasks.test {
    useJUnitPlatform()
}

compose.desktop {
    application {
        mainClass = "kordwin.desktop.MainKt"
        jvmArgs += listOf("-Dfile.encoding=UTF-8", "-Xmx256m")
        nativeDistributions {
            targetFormats(TargetFormat.Msi, TargetFormat.Exe)
            packageName = "Kordwin"
            packageVersion = "0.1.0"
            description = "Kordwin — Compose Multiplatform Material 3 Expressive desktop client"
            vendor = "Kordwin"
            modules("java.prefs", "jdk.unsupported")
            windows {
                menuGroup = "Kordwin"
                upgradeUuid = "1f7a5e6d-9c30-4b1d-8b6c-1d2f3a4b5c6d"
                shortcut = true
                dirChooser = true
                perUserInstall = true
            }
        }
        buildTypes {
            release {
                proguard { isEnabled = false }
                aot {
                    mode = providers.gradleProperty("cmpAot").orNull?.let {
                        if (it == "off") AotMode.None else AotMode.AotPrebuild
                    } ?: AotMode.AotPrebuild
                    logging = true
                }
            }
        }
    }
}
