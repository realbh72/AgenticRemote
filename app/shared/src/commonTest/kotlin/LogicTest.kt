import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull

class LogicTest {
    @Test
    fun onlyPrivateAddressesAreAccepted() {
        assertEquals(Target("http://100.101.102.103:7717", null), target("100.101.102.103"))
        assertEquals(Target("http://100.101.102.103:80", "AB-CD"), target(" http://100.101.102.103:80/#pair=AB-CD "))
        assertEquals(Target("http://localhost:7717", null), target("localhost"))
        assertEquals(Target("http://pc.tail1234.ts.net:7717", null), target("pc.tail1234.ts.net"))
        assertEquals(Target("https://pc.tail1234.ts.net", "X"), target("https://pc.tail1234.ts.net/#pair=X"))
        assertEquals(Target("https://example.com", null), target("example.com"))
        for (bad in listOf(
            "", "http://192.168.1.5:7717", "http://example.com", "http://100.128.0.1", "http://100.63.0.1", "ftp://localhost",
            "http://localhost@example.com", "http://100.100.100.100.example.com", "http://127.0.0.1.nip.io", "a b",
        )) assertNull(target(bad), bad)
    }

    @Test
    fun hashesMatchTheStandard() {
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", sha256(ByteArray(0)))
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", sha256("abc".encodeToByteArray()))
        assertEquals("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0", sha256(ByteArray(1_000_000) { 97 }))
    }

    private fun events(vararg data: String) = data.mapIndexed { i, d ->
        json.decodeFromString<Event>("""{"seq":${i + 1},"time":0,"data":$d}""")
    }

    @Test
    fun anAnsweredRequestGoesAway() {
        val ask = arrayOf(
            """{"kind":"tool","tool_id":"t","tool":"Bash","detail":"ls","preview":""}""",
            """{"kind":"approval","request":"r","tool_id":"t","tool":"Bash","detail":"ls","preview":"","why":"","app":null,"session_rule":["ls *"]}""",
        )
        val waiting = activity(events(*ask))
        assertEquals(listOf("ls *"), assertIs<Request.Approval>(waiting.requests.single()).rules)
        val denied = activity(events(*ask, """{"kind":"answered","request":"r","decision":"deny","answers":{}}"""))
        assertEquals(emptyList(), denied.requests)
        assertEquals(true, assertIs<Item.Tool>(denied.items.single()).denied)
    }

    @Test
    fun messagesFromTheHostAreUnderstood() {
        val m = json.decodeFromString<ToApp>("""{"type":"event","session":"s","seq":3,"time":1,"data":{"kind":"text","text":"Hi"}}""")
        assertEquals("Hi", assertIs<ToApp.Happened>(m).data.text("text"))
        val p = json.decodeFromString<ToApp>("""{"type":"problem","code":"failed","detail":"x","id":null}""")
        assertNull(assertIs<ToApp.Problem>(p).id)
    }

    @Test
    fun codeIsKeptExactly() {
        assertEquals(
            listOf(Block("Try **this**:", false), Block("  a\n\n```b", true), Block("Done", false)),
            blocks("Try **this**:\n```sh\n  a\n\n```b\n```\n\nDone"),
        )
    }
}
