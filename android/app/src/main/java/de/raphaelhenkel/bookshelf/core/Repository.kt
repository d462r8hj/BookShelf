package de.raphaelhenkel.bookshelf.core

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import uniffi.bookshelf_core.Book
import uniffi.bookshelf_core.BookFormat
import uniffi.bookshelf_core.CatalogPage
import uniffi.bookshelf_core.CatalogRef
import uniffi.bookshelf_core.CoreException
import uniffi.bookshelf_core.DeviceInfo
import uniffi.bookshelf_core.BookLibrary
import uniffi.bookshelf_core.LibraryEntry
import uniffi.bookshelf_core.ServerClient
import uniffi.bookshelf_core.ServerConfig
import uniffi.bookshelf_core.ServerStore
import uniffi.bookshelf_core.Shelf
import uniffi.bookshelf_core.bookFormat
import uniffi.bookshelf_core.formatExtension
import uniffi.bookshelf_core.formatNeedsConversion

/** The app's state. All calls into the core run on the IO dispatcher. */
class Repository(private val context: Context) {
    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()
    private val transport = OkHttpTransport(http)
    private val dataDir = File(context.filesDir, "bookshelf").path
    private val library = BookLibrary(dataDir)
    private val serverStore = ServerStore(dataDir)
    private val secrets = Secrets(context)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val clients = ConcurrentHashMap<String, ServerClient>()
    private val downloadJobs = ConcurrentHashMap<String, Job>()

    @Suppress("HardwareIds")
    val device = DeviceInfo(
        id = Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: "android",
        name = "BookShelf (${Build.MODEL})",
    )

    private val _servers = MutableStateFlow(serverStore.servers())
    val servers: StateFlow<List<ServerConfig>> = _servers.asStateFlow()

    private val _entries = MutableStateFlow(library.entries())
    val entries: StateFlow<List<LibraryEntry>> = _entries.asStateFlow()

    private val _downloaded = MutableStateFlow(library.downloadedIds().toSet())
    val downloaded: StateFlow<Set<String>> = _downloaded.asStateFlow()

    /** Running downloads: book id → 0…1, or -1 while the size is unknown. */
    private val _progress = MutableStateFlow<Map<String, Float>>(emptyMap())
    val progress: StateFlow<Map<String, Float>> = _progress.asStateFlow()

    private suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) { block() }

    private fun refreshLibrary() {
        _entries.value = library.entries()
        _downloaded.value = library.downloadedIds().toSet()
    }

    // MARK: Servers

    fun client(serverId: String): ServerClient? = clients[serverId] ?: serverStore.server(serverId)?.let { server ->
        ServerClient(server, secrets.secret(server.id) ?: "", secrets.kosync(server.id), device, transport)
            .also { clients[server.id] = it }
    }

    fun secret(serverId: String) = secrets.secret(serverId)
    fun kosyncSecret(serverId: String) = secrets.kosync(serverId)

    /** Checks the connection, then stores the server. */
    suspend fun saveServer(server: ServerConfig, secret: String, kosync: String?) = io {
        ServerClient(server, secret, kosync, device, transport).validate()
        secrets.save(server.id, secret, kosync)
        serverStore.save(server)
        clients.remove(server.id)
        _servers.value = serverStore.servers()
    }

    suspend fun removeServer(server: ServerConfig) = io {
        serverStore.remove(server.id)
        secrets.remove(server.id)
        library.removeServer(server.id)
        clients.remove(server.id)
        _servers.value = serverStore.servers()
        refreshLibrary()
    }

    // MARK: Browsing

    suspend fun homeShelves(): List<Pair<ServerConfig, Result<List<Shelf>>>> = io {
        servers.value.map { server ->
            server to runCatching { client(server.id)?.homeShelves() ?: emptyList() }
        }
    }

    suspend fun catalog(serverId: String, reference: CatalogRef?): CatalogPage = io {
        val client = client(serverId) ?: throw CoreException.Invalid(serverId)
        client.catalog(reference)
    }

    suspend fun search(query: String): List<Pair<ServerConfig, Result<List<Book>>>> = io {
        servers.value.map { server -> server to runCatching { client(server.id)?.search(query) ?: emptyList() } }
    }

    fun searchLibrary(query: String): List<LibraryEntry> {
        val q = query.trim().lowercase()
        if (q.isEmpty()) return emptyList()
        return entries.value.filter { entry ->
            val book = entry.book
            book.title.lowercase().contains(q) ||
                book.authors.any { it.lowercase().contains(q) } ||
                (book.series?.lowercase()?.contains(q) ?: false)
        }
    }

    /** Fresh details and the server's reading position for the detail sheet. */
    suspend fun refresh(book: Book): Book = io {
        val client = client(book.serverId) ?: return@io book
        val fresh = runCatching { client.reload(book) }.getOrDefault(book)
        library.refresh(fresh)
        val remote = runCatching { client.remoteProgress(fresh, library.localFile(fresh)) }.getOrNull()
        if (remote != null && library.contains(fresh.id)) library.startPosition(fresh, remote)
        refreshLibrary()
        fresh
    }

    // MARK: Library

    fun entry(id: String): LibraryEntry? = entries.value.firstOrNull { it.book.id == id }

    suspend fun addToLibrary(book: Book) = io { library.add(book); refreshLibrary() }
    suspend fun removeFromLibrary(book: Book) = io { library.remove(book.id); refreshLibrary() }

    suspend fun setFinished(book: Book, finished: Boolean) = io {
        library.setFinished(book, finished)
        refreshLibrary()
        val client = client(book.serverId)
        if (client != null && client.supportsReadState()) {
            client.setFinished(finished, book)
            library.markSynced(book.id, finished)
        }
    }

    // MARK: Downloads

    fun localFile(book: Book): String? = library.localFile(book)

    fun download(book: Book, onError: (Throwable) -> Unit = {}) {
        if (downloadJobs[book.id]?.isActive == true) return
        downloadJobs[book.id] = scope.launch {
            try {
                library.add(book)
                val client = client(book.serverId) ?: throw CoreException.Invalid(book.serverId)
                val request = client.fileRequest(book) ?: throw IllegalStateException("no file")
                val target = File(library.downloadPath(book))
                target.parentFile?.mkdirs()
                val partial = File(target.path + ".part")
                http.newCall(transport.okRequest(request)).execute().use { response ->
                    if (!response.isSuccessful) throw CoreException.UnexpectedStatus(response.code.toUShort())
                    val body = response.body ?: throw CoreException.Network("empty body")
                    val total = body.contentLength()
                    body.byteStream().use { input ->
                        partial.outputStream().use { output ->
                            val buffer = ByteArray(64 * 1024)
                            var done = 0L
                            while (isActive) {
                                val n = input.read(buffer)
                                if (n < 0) break
                                output.write(buffer, 0, n)
                                done += n
                                val value = if (total > 0) done.toFloat() / total else -1f
                                _progress.value = _progress.value + (book.id to value)
                            }
                        }
                    }
                }
                if (isActive) {
                    partial.renameTo(target)
                } else {
                    partial.delete()
                }
            } catch (e: Throwable) {
                if (e !is kotlinx.coroutines.CancellationException) withContext(Dispatchers.Main) { onError(e) }
            } finally {
                _progress.value = _progress.value - book.id
                downloadJobs.remove(book.id)
                refreshLibrary()
            }
        }
    }

    fun cancelDownload(book: Book) {
        downloadJobs[book.id]?.cancel()
    }

    suspend fun removeDownload(book: Book) = io { library.removeDownload(book.id); refreshLibrary() }

    fun downloadsSize(): Long = library.downloadsSize().toLong()

    /** Deletes every downloaded book, converted file and cached cover. Returns the bytes freed. */
    suspend fun deleteAllLocalFiles(): Long = io {
        downloadJobs.values.forEach { it.cancel() }
        val freed = library.deleteAllLocalFiles(context.cacheDir.path).toLong()
        refreshLibrary()
        freed
    }

    // MARK: Reading

    /**
     * Opens a downloaded book in a reader app. Returns false when no app can show it.
     * BookShelf for Android has no built-in reader yet (see BACKLOG.md).
     */
    suspend fun open(book: Book): Boolean {
        val path = localFile(book) ?: return false
        io {
            library.markOpened(book)
            client(book.serverId)?.let { client ->
                runCatching { client.remoteProgress(book, path) }.getOrNull()?.let { library.startPosition(book, it) }
            }
            refreshLibrary()
        }
        val format = bookFormat(book)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", File(path))
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, mimeType(format))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(Intent.createChooser(intent, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        } catch (e: ActivityNotFoundException) {
            false
        }
    }

    companion object {
        fun mimeType(format: BookFormat): String = when {
            format == BookFormat.EPUB || format == BookFormat.KEPUB -> "application/epub+zip"
            format == BookFormat.PDF -> "application/pdf"
            format == BookFormat.CBZ -> "application/vnd.comicbook+zip"
            format == BookFormat.CBR -> "application/vnd.comicbook-rar"
            format == BookFormat.TXT -> "text/plain"
            format == BookFormat.FB2 -> "application/x-fictionbook+xml"
            formatNeedsConversion(format) -> "application/x-mobipocket-ebook"
            else -> "application/${formatExtension(format)}"
        }
    }
}
