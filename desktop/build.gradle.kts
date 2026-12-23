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

// P8-R3: render-only fixtures and preview composables live in a separate source
// set. They are not part of the production jar or packaged runtime classpath;
// only dev `run` and the `renderOffscreen` task opt into this classpath.
val renderSourceSet = sourceSets.create("render") {
    kotlin.srcDir("src/render/kotlin")
}
configurations.named("renderImplementation") {
    extendsFrom(configurations.getByName("implementation"))
}
dependencies {
    "renderImplementation"(sourceSets.main.get().output)
}
tasks.register<JavaExec>("renderOffscreen") {
    group = "verification"
    description = "Render offscreen PNG previews with render-only fixtures"
    dependsOn(tasks.named("renderClasses"))
    classpath = renderSourceSet.runtimeClasspath
    mainClass.set("kordwin.desktop.MainKt")
    jvmArgs("-Dfile.encoding=UTF-8", "-Xmx512m", "-Dkordwin.render.registration=kordwin.desktop.RenderRegistration")
    args = listOf("--render-dir", layout.projectDirectory.dir("build/render").asFile.absolutePath)
}
gradle.projectsEvaluated {
    tasks.findByName("run")?.let { t ->
        if (t is JavaExec) {
            t.classpath = renderSourceSet.runtimeClasspath
            t.jvmArgs("-Dkordwin.render.registration=kordwin.desktop.RenderRegistration")
        }
    }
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

// P8-R2a: place kordwin-sidecar.exe (plus README/licenses) next to Kordwin.exe
// in the release app-image BEFORE jpackage builds MSI/EXE installers, so the
// installed application contains the sidecar and can locate it from a spaced
// install path like C:\Program Files\Kordwin.
tasks.matching { it.name == "createReleaseDistributable" }.configureEach {
    doLast {
        val root = layout.buildDirectory.dir("compose/binaries/main-release/app").get().asFile
        val appDir = if (File(root, "Kordwin.exe").isFile) root
            else root.listFiles()?.firstOrNull { it.isDirectory && File(it, "Kordwin.exe").isFile }
        if (appDir != null) {
            val sidecar = project.file("sidecar-dist/kordwin-sidecar.exe")
            if (sidecar.isFile) {
                sidecar.copyTo(File(appDir, sidecar.name), overwrite = true)
                println("SIDECAR_BUNDLED path=${File(appDir, sidecar.name).absolutePath}")
            } else {
                println("SIDECAR_BUNDLED skipped_missing=${sidecar.absolutePath}")
            }
            val rd = project.file("README.txt")
            if (rd.isFile) rd.copyTo(File(appDir, "README.txt"), overwrite = true)
            val lic = project.file("licenses")
            if (lic.isDirectory) lic.copyRecursively(File(appDir, "licenses"), overwrite = true)
            // P8-R2b size budget: the default 64-bit runtime uses compressed oops
            // and classes.jsa; classes_nocoops.jsa is only for -XX:-UseCompressedOops
            // and adds ~14.9MB to the unpacked app-image. Drop it before packaging.
            val nocoops = File(appDir, "runtime/bin/server/classes_nocoops.jsa")
            if (nocoops.isFile) {
                val removed = nocoops.delete()
                println("RUNTIME_NONOOPS_REMOVED removed=$removed bytes=14942208")
            }
        } else {
            println("SIDECAR_BUNDLED app_image_not_found=${root.absolutePath}")
        }
    }
}
