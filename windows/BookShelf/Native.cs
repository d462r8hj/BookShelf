using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace BookShelf;

/// <summary>An error from the Rust core, with a translated message.</summary>
public sealed class CoreException(string message, JsonNode? error) : Exception(message)
{
    public JsonNode? Error { get; } = error;
    public string Kind => Error?["kind"]?.GetValue<string>() ?? "";
}

/// <summary>The Rust core (bookshelf_desktop.dll): one JSON dispatcher.</summary>
public static class Native
{
    private const string Dll = "bookshelf_desktop.dll";

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr bs_init(byte[] dataDir, byte[] cacheDir, byte[] device, byte[] language);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr bs_call(byte[] method, byte[] args);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void bs_free(IntPtr ptr);

    private static byte[] Utf8(string text) => Encoding.UTF8.GetBytes(text + "\0");

    private static JsonNode? Unwrap(IntPtr ptr)
    {
        var text = Marshal.PtrToStringUTF8(ptr) ?? "null";
        bs_free(ptr);
        var result = JsonNode.Parse(text);
        if (result?["err"] is JsonNode error)
        {
            throw new CoreException(result["message"]?.GetValue<string>() ?? "Error", error);
        }
        return result?["ok"];
    }

    public static void Init(string dataDir, string cacheDir, string device, string language) =>
        Unwrap(bs_init(Utf8(dataDir), Utf8(cacheDir), Utf8(device), Utf8(language)));

    public static JsonNode? CallSync(string method, object? args = null)
    {
        var json = JsonSerializer.Serialize(args ?? new { });
        return Unwrap(bs_call(Utf8(method), Utf8(json)));
    }

    /// <summary>Runs a core call on a worker thread.</summary>
    public static Task<JsonNode?> Call(string method, object? args = null) => Task.Run(() => CallSync(method, args));
}

/// <summary>Translations from the core (English and German).</summary>
public static class L
{
    private static Dictionary<string, string> strings = new();

    public static void Load()
    {
        var node = Native.CallSync("strings");
        strings = node?.AsObject().ToDictionary(p => p.Key, p => p.Value?.GetValue<string>() ?? "") ?? new();
    }

    public static string T(string key, params object[] args)
    {
        var template = strings.TryGetValue(key, out var t) ? t : key;
        var output = new StringBuilder();
        var next = 0;
        for (var i = 0; i < template.Length; i++)
        {
            var c = template[i];
            if (c != '%')
            {
                output.Append(c);
                continue;
            }
            if (i + 1 < template.Length && template[i + 1] == '%')
            {
                output.Append('%');
                i++;
                continue;
            }
            var spec = new StringBuilder();
            while (i + 1 < template.Length)
            {
                var d = template[++i];
                spec.Append(d);
                if (char.IsLetter(d)) break;
            }
            var s = spec.ToString();
            var dollar = s.IndexOf('$');
            var index = dollar > 0 && int.TryParse(s[..dollar], out var n) ? n - 1 : next++;
            output.Append(index < args.Length ? args[index]?.ToString() : "");
        }
        return output.ToString();
    }

    public static string Plural(string key, long count) => T(count == 1 ? $"{key}_one" : $"{key}_other", count);
}

/// <summary>JSON helpers.</summary>
public static class J
{
    public static string S(this JsonNode? node, string key) => node?[key] is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";
    public static string? OS(this JsonNode? node, string key) => node?[key] is JsonValue v && v.TryGetValue<string>(out var s) ? s : null;
    public static double D(this JsonNode? node, string key) => node?[key] is JsonValue v && v.TryGetValue<double>(out var d) ? d : 0;
    public static bool B(this JsonNode? node, string key) => node?[key] is JsonValue v && v.TryGetValue<bool>(out var b) && b;
    public static IEnumerable<JsonNode> A(this JsonNode? node, string key) => (node?[key] as JsonArray)?.OfType<JsonNode>() ?? [];
    public static IEnumerable<JsonNode> Items(this JsonNode? node) => (node as JsonArray)?.OfType<JsonNode>() ?? [];

    /// <summary>A detached copy, so the node can be used in another tree or request.</summary>
    public static JsonNode Copy(this JsonNode node) => JsonNode.Parse(node.ToJsonString())!;
}
