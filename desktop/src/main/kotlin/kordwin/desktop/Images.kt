@file:OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)

package kordwin.desktop

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.jetbrains.skia.Image as SkiaImage

class CoverLoader(private val client: SidecarClient) {
    private val cache = ConcurrentHashMap<String, ImageBitmap>()

    suspend fun load(url: String?, size: String = "w226"): ImageBitmap? {
        if (url.isNullOrBlank()) return null
        val key = "$size|$url"
        cache[key]?.let { return it }
        return withContext(Dispatchers.IO) {
            try {
                val res = client.callAsync(
                    "media.cover",
                    buildJsonObject {
                        put("url", url)
                        put("size", size)
                    },
                    30_000,
                )
                val pathStr = res.str("path") ?: return@withContext null
                val path = Path.of(pathStr).toRealPath()
                val dataRoot = client.dataDir.toRealPath()
                if (!path.startsWith(dataRoot)) return@withContext null
                if (!Files.isRegularFile(path)) return@withContext null
                val bytes = Files.readAllBytes(path)
                val bmp = SkiaImage.makeFromEncoded(bytes).toComposeImageBitmap()
                cache[key] = bmp
                bmp
            } catch (_: Exception) {
                null
            }
        }
    }
}

fun coverPathWithinDataDir(dataDir: Path, candidate: Path): Boolean = runCatching {
    candidate.toRealPath().startsWith(dataDir.toRealPath())
}.getOrDefault(false)

@Composable
fun CoverArt(
    loader: CoverLoader?,
    url: String?,
    size: String = "w226",
    modifier: Modifier = Modifier,
    corner: Dp = 12.dp,
) {
    val shape = RoundedCornerShape(corner)
    val bitmap by produceState<ImageBitmap?>(initialValue = null, key1 = url, key2 = size, key3 = loader) {
        value = if (loader != null && !url.isNullOrBlank()) loader.load(url, size) else null
    }
    Box(
        modifier = modifier.clip(shape),
        contentAlignment = Alignment.Center,
    ) {
        val bmp = bitmap
        if (bmp != null) {
            Image(
                bitmap = bmp,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Surface(
                modifier = Modifier.fillMaxSize(),
                shape = shape,
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            ) {
                Box(contentAlignment = Alignment.Center) {
                    if (loader != null && !url.isNullOrBlank()) {
                        LoadingIndicator(modifier = Modifier.size(22.dp))
                    } else {
                        SymbolIcon("music_note", size = 24.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}
