package de.raphaelhenkel.bookshelf.ui

import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.LibraryBooks
import androidx.compose.material.icons.filled.AutoStories
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.raphaelhenkel.bookshelf.BookShelfApp
import de.raphaelhenkel.bookshelf.R
import de.raphaelhenkel.bookshelf.core.Repository
import kotlinx.coroutines.launch
import uniffi.bookshelf_core.Book
import uniffi.bookshelf_core.CatalogRef
import uniffi.bookshelf_core.ServerConfig
import uniffi.bookshelf_core.bookFormat
import uniffi.bookshelf_core.bookIsReadable
import uniffi.bookshelf_core.bookPreferredLink
import uniffi.bookshelf_core.entryIsFinished
import uniffi.bookshelf_core.entryProgress
import uniffi.bookshelf_core.formatDisplayName
import uniffi.bookshelf_core.serverDisplayName

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val repository = (application as BookShelfApp).repository
        setContent { BookShelfTheme { AppRoot(repository) } }
    }
}

/** Pages pushed over the tabs. */
sealed interface Page {
    data class Catalog(val serverId: String, val reference: CatalogRef?) : Page
    data object Settings : Page
    data class ServerEditor(val server: ServerConfig?) : Page
}

class Navigator {
    val stack = mutableStateListOf<Page>()
    var book by mutableStateOf<Book?>(null)

    fun push(page: Page) {
        stack.add(page)
        book = null
    }

    fun pop() {
        if (stack.isNotEmpty()) stack.removeAt(stack.lastIndex)
    }

    fun showBook(book: Book) {
        this.book = book
    }
}

private data class Tab(val title: Int, val icon: androidx.compose.ui.graphics.vector.ImageVector)

private val tabs = listOf(
    Tab(R.string.tab_reading_now, Icons.Filled.AutoStories),
    Tab(R.string.tab_library, Icons.AutoMirrored.Filled.LibraryBooks),
    Tab(R.string.tab_catalogs, Icons.Filled.GridView),
    Tab(R.string.tab_search, Icons.Filled.Search),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppRoot(repository: Repository) {
    val nav = remember { Navigator() }
    var tab by rememberSaveable { mutableStateOf(0) }
    val page = nav.stack.lastOrNull()
    BackHandler(enabled = page != null) { nav.pop() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {},
                navigationIcon = {
                    if (page != null) {
                        IconButton(onClick = nav::pop) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                        }
                    }
                },
                actions = {
                    if (page == null) {
                        IconButton(onClick = { nav.push(Page.Settings) }) {
                            Icon(Icons.Filled.Settings, contentDescription = stringResource(R.string.settings))
                        }
                    }
                },
            )
        },
        bottomBar = {
            NavigationBar {
                tabs.forEachIndexed { index, item ->
                    NavigationBarItem(
                        selected = tab == index && page == null,
                        onClick = {
                            nav.stack.clear()
                            tab = index
                        },
                        icon = { Icon(item.icon, contentDescription = null) },
                        label = { Text(stringResource(item.title)) },
                    )
                }
            }
        },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding)) {
            when (page) {
                is Page.Catalog -> CatalogScreen(repository, nav, page.serverId, page.reference)
                is Page.Settings -> SettingsScreen(repository, nav)
                is Page.ServerEditor -> ServerEditorScreen(repository, nav, page.server)
                null -> when (tab) {
                    0 -> HomeScreen(repository, nav)
                    1 -> LibraryScreen(repository, nav)
                    2 -> CatalogsScreen(repository, nav)
                    else -> SearchScreen(repository, nav)
                }
            }
        }
    }

    nav.book?.let { book ->
        ModalBottomSheet(
            onDismissRequest = { nav.book = null },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        ) {
            BookDetail(repository, book) { nav.book = null }
        }
    }
}

// MARK: Book detail

@Composable
fun BookDetail(repository: Repository, initial: Book, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var book by remember(initial.id) { mutableStateOf(initial) }
    val entries by repository.entries.collectAsState()
    val downloaded by repository.downloaded.collectAsState()
    val progress by repository.progress.collectAsState()
    var expanded by remember { mutableStateOf(false) }
    LaunchedEffect(initial.id) { book = repository.refresh(initial) }

    val entry = entries.firstOrNull { it.book.id == book.id }
    val isDownloaded = book.id in downloaded
    val downloading = progress[book.id]
    val finished = entry?.let { entryIsFinished(it) } ?: (book.serverFinished == true)
    val read = entry?.let { entryProgress(it) } ?: book.serverProgress ?: 0.0
    val format = bookFormat(book)
    val noReader = stringResource(R.string.no_reader_app, formatDisplayName(format))
    val streamingOnly = stringResource(R.string.streaming_not_supported)
    val unsupported = stringResource(R.string.format_not_supported, formatDisplayName(format))

    fun toast(text: String) = Toast.makeText(context, text, Toast.LENGTH_LONG).show()
    val errorTexts = ErrorTexts.current(context)

    fun openOrDownload() {
        when {
            !bookIsReadable(book) || bookPreferredLink(book) == null -> toast(unsupported)
            isDownloaded -> scope.launch { if (!repository.open(book)) toast(noReader) }
            book.komga?.profile == "DIVINA" && !uniffi.bookshelf_core.formatCanOpenLocally(format) -> toast(streamingOnly)
            else -> repository.download(book) { toast(errorTexts.describe(it)) }
        }
    }

    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Cover(repository, book, width = 180.dp)
        Spacer(Modifier.height(16.dp))
        Text(book.title, style = MaterialTheme.typography.headlineSmall, fontFamily = FontFamily.Serif, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
        if (book.authors.isNotEmpty()) {
            Text(book.authors.joinToString(", "), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        }
        seriesLine(book)?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center) }
        Spacer(Modifier.height(16.dp))

        if (downloading != null) {
            DownloadBar(downloading)
            TextButton(onClick = { repository.cancelDownload(book) }) {
                Text(
                    if (downloading >= 0) stringResource(R.string.downloading, (downloading * 100).toInt()) + " · " + stringResource(R.string.cancel_download)
                    else stringResource(R.string.cancel_download),
                )
            }
        } else {
            Button(
                onClick = ::openOrDownload,
                modifier = Modifier.fillMaxWidth().height(52.dp),
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary),
            ) {
                Text(
                    when {
                        finished -> stringResource(R.string.read_again)
                        read > 0.001 -> stringResource(R.string.continue_percent, percent(read))
                        else -> stringResource(R.string.read)
                    },
                    style = MaterialTheme.typography.titleMedium,
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedButton(
                onClick = {
                    if (isDownloaded) scope.launch { repository.removeDownload(book) }
                    else repository.download(book) { toast(errorTexts.describe(it)) }
                },
                enabled = downloading == null,
                modifier = Modifier.weight(1f),
            ) { Text(stringResource(if (isDownloaded) R.string.remove_download else R.string.download)) }
            OutlinedButton(
                onClick = {
                    scope.launch {
                        try {
                            repository.setFinished(book, !finished)
                        } catch (e: Exception) {
                            toast(errorTexts.describe(e))
                        }
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text(stringResource(if (finished) R.string.mark_unread else R.string.mark_read)) }
        }
        TextButton(onClick = {
            scope.launch { if (entry != null) repository.removeFromLibrary(book) else repository.addToLibrary(book) }
        }) { Text(stringResource(if (entry != null) R.string.remove_from_library else R.string.add_to_library)) }

        book.summary?.let { summary ->
            Column(Modifier.fillMaxWidth().padding(top = 8.dp)) {
                Text(stringResource(R.string.description), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                Text(summary, maxLines = if (expanded) Int.MAX_VALUE else 5, style = MaterialTheme.typography.bodyMedium)
                TextButton(onClick = { expanded = !expanded }) { Text(stringResource(if (expanded) R.string.less else R.string.more)) }
            }
        }

        Column(Modifier.fillMaxWidth().padding(top = 8.dp)) {
            DetailRow(stringResource(R.string.format), book.links.joinToString(", ") { formatDisplayName(it.format) }.ifEmpty { null })
            DetailRow(stringResource(R.string.pages), book.komga?.pageCount?.takeIf { it > 0u }?.toString())
            DetailRow(stringResource(R.string.size), bookPreferredLink(book)?.size?.takeIf { it > 0 }?.let { bytesText(it) })
            DetailRow(stringResource(R.string.published), book.published?.take(4))
            DetailRow(stringResource(R.string.publisher), book.publisher)
            DetailRow(stringResource(R.string.tags), book.tags.take(6).joinToString(", ").ifEmpty { null })
            DetailRow(stringResource(R.string.server), repository.servers.value.firstOrNull { it.id == book.serverId }?.let { serverDisplayName(it) })
            if (isDownloaded) DetailRow(stringResource(R.string.offline), stringResource(R.string.downloaded))
        }
        TextButton(onClick = onClose) { Text(stringResource(R.string.close)) }
    }
}

@Composable
private fun DetailRow(title: String, value: String?) {
    if (value == null) return
    Row(Modifier.fillMaxWidth().padding(vertical = 10.dp)) {
        Text(title, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
        Text(value, textAlign = TextAlign.End, modifier = Modifier.weight(2f))
    }
    HorizontalDivider()
}

/** Error messages outside of composition (toasts from callbacks). */
class ErrorTexts(private val context: android.content.Context) {
    fun describe(error: Throwable): String = with(context) {
        when (error) {
            is uniffi.bookshelf_core.CoreException.Network -> getString(R.string.error_network, error.detail)
            is uniffi.bookshelf_core.CoreException.Unauthorized -> getString(R.string.error_unauthorized)
            is uniffi.bookshelf_core.CoreException.Forbidden -> getString(R.string.error_forbidden)
            is uniffi.bookshelf_core.CoreException.NotFound -> getString(R.string.error_not_found, error.path)
            is uniffi.bookshelf_core.CoreException.Server -> getString(R.string.error_server, error.status.toInt())
            is uniffi.bookshelf_core.CoreException.UnexpectedStatus -> getString(R.string.error_status, error.status.toInt())
            is uniffi.bookshelf_core.CoreException.CalibreLogin -> getString(R.string.error_calibre_login)
            is uniffi.bookshelf_core.CoreException.ReadState -> getString(R.string.error_read_state)
            is IllegalStateException -> getString(R.string.error_no_file)
            else -> error.localizedMessage ?: error.javaClass.simpleName
        }
    }

    companion object {
        fun current(context: android.content.Context) = ErrorTexts(context)
    }
}
