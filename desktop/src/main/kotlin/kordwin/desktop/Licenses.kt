package kordwin.desktop

data class LicenseEntry(
    val id: String,
    val title: String,
    val component: String,
    val license: String,
    val resource: String,
)

object Licenses {
    val entries: List<LicenseEntry> = listOf(
        LicenseEntry(
            id = "material-symbols",
            title = "Material Symbols Outlined（子集化可变字体）",
            component = "Google Material Symbols",
            license = "Apache License 2.0",
            resource = "licenses/MaterialSymbols-LICENSE.txt",
        ),
        LicenseEntry(
            id = "roboto-flex",
            title = "Roboto Flex 可变字体",
            component = "Google Fonts · Roboto Flex",
            license = "SIL Open Font License 1.1",
            resource = "licenses/RobotoFlex-OFL.txt",
        ),
        LicenseEntry(
            id = "material-color-utilities",
            title = "Material Color Utilities（HCT/CAM16 动态配色）",
            component = "Google material-color-utilities",
            license = "Apache License 2.0",
            resource = "licenses/MaterialColorUtilities-LICENSE.txt",
        ),
    )

    fun loadText(entry: LicenseEntry): String = runCatching {
        Licenses::class.java.classLoader.getResourceAsStream(entry.resource)
            ?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
            ?: ""
    }.getOrDefault("")
}
