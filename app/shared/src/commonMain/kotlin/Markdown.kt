import androidx.compose.material3.ColorScheme
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle

/** Part of a reply: ordinary text, or a block of code. */
data class Block(val text: String, val code: Boolean)

fun blocks(markdown: String): List<Block> {
    val out = mutableListOf<Block>()
    val lines = mutableListOf<String>()
    var fence: String? = null
    fun end(code: Boolean) {
        val text = lines.joinToString("\n").let { if (code) it else it.trim('\n') }
        if (text.isNotEmpty()) out += Block(text, code)
        lines.clear()
    }
    for (line in markdown.lines()) {
        val t = line.trimStart()
        if (fence == null && t.startsWith("```")) {
            end(false)
            fence = t.takeWhile { it == '`' }
        } else if (fence != null && t.trimEnd() == fence) {
            end(true)
            fence = null
        } else lines += line
    }
    end(fence != null)
    return out
}

private val inline = Regex("""`([^`\n]+)`|\*\*(\S(?:[^\n]*?\S)?)\*\*|(?<![\w*])\*([^\s*](?:[^*\n]*[^\s*])?)\*(?![\w*])""")

/** Headings, bullets, bold, italics and code. Everything else stays as written. */
fun styled(text: String, colours: ColorScheme): AnnotatedString = buildAnnotatedString {
    val lines = text.lines()
    lines.forEachIndexed { i, line ->
        val heading = Regex("^#{1,6} +").find(line)
        val bullet = Regex("^( *)[-*] +").find(line)
        val rest = line.drop((heading ?: bullet)?.value?.length ?: 0)
        if (bullet != null) append(bullet.groupValues[1] + "•  ")
        withStyle(SpanStyle(fontWeight = if (heading != null) FontWeight.Bold else null)) {
            var at = 0
            for (m in inline.findAll(rest)) {
                append(rest.substring(at, m.range.first))
                val (code, bold, italic) = m.destructured
                when {
                    code.isNotEmpty() -> withStyle(
                        SpanStyle(fontFamily = FontFamily.Monospace, background = colours.surfaceContainerHighest),
                    ) { append(code) }
                    bold.isNotEmpty() -> withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(bold.replace("`", "")) }
                    else -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { append(italic) }
                }
                at = m.range.last + 1
            }
            append(rest.substring(at))
        }
        if (i < lines.lastIndex) append('\n')
    }
}
