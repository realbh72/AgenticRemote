/** A host address and, if the user pasted the whole link, its pairing code. */
data class Target(val url: String, val code: String?)

/**
 * Reads what the user typed. Null means it is not an address we should use:
 * without HTTPS, anyone on the same network could read and change everything,
 * so plain HTTP is only for this device and for Tailscale, which encrypts it.
 */
fun target(typed: String): Target? {
    val code = typed.substringAfter("#pair=", "").trim().ifEmpty { null }
    var url = typed.substringBefore('#').trim().trimEnd('/')
    if (url.isEmpty() || url.any { it.isWhitespace() }) return null
    if ("://" !in url) url = (if (private(hostOf(url))) "http://" else "https://") + url
    val scheme = url.substringBefore("://").lowercase()
    val rest = url.substringAfter("://")
    val host = hostOf(rest)
    if (host.isEmpty() || '@' in rest || scheme != "https" && !(scheme == "http" && private(host))) return null
    if (scheme == "http" && ':' !in rest.substringBefore('/').removePrefix("[").substringAfter(']', rest)) {
        return Target("http://$rest:7717", code)
    }
    return Target("$scheme://$rest", code)
}

private fun hostOf(rest: String): String {
    val authority = rest.substringBefore('/')
    return if (authority.startsWith("[")) authority.substringBefore(']') + "]" else authority.substringBefore(':')
}

private fun private(host: String): Boolean {
    val h = host.lowercase()
    if (h == "localhost" || h == "[::1]" || h.endsWith(".ts.net")) return true
    val p = h.split('.').map { it.toIntOrNull() ?: return false }
    return p.size == 4 && p.all { it in 0..255 } && (p[0] == 127 || p[0] == 100 && p[1] in 64..127)
}
