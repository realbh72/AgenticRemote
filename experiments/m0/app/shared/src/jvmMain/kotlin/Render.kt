import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import org.jetbrains.skia.EncodedImageFormat
import java.io.File

fun main(args: Array<String>) {
    val out = File(args[0]).apply { mkdirs() }
    for ((name, w, h) in listOf(Triple("phone", 412, 915), Triple("desktop", 1200, 760))) {
        for (dark in listOf(false, true)) {
            val scene = ImageComposeScene(w * 2, h * 2, Density(2f)) { App(dark) }
            // Resources load asynchronously, so give them some frames.
            repeat(30) { scene.render(it * 16_000_000L); Thread.sleep(20) }
            val png = scene.render(600_000_000L).encodeToData(EncodedImageFormat.PNG)!!
            File(out, "$name-${if (dark) "dark" else "light"}.png").writeBytes(png.bytes)
            scene.close()
        }
    }
}
