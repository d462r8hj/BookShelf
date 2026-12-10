package de.raphaelhenkel.bookshelf.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import de.raphaelhenkel.bookshelf.R
import de.raphaelhenkel.bookshelf.core.Repository
import kotlinx.coroutines.launch
import uniffi.bookshelf_core.Book
import uniffi.bookshelf_core.CatalogPage
import uniffi.bookshelf_core.CatalogRef
import uniffi.bookshelf_core.ServerConfig
import uniffi.bookshelf_core.ServerKind
import uniffi.bookshelf_core.Shelf
import uniffi.bookshelf_core.coreVersion
import uniffi.bookshelf_core.entryIsFinished
import uniffi.bookshelf_core.entryIsStarted
import uniffi.bookshelf_core.newServerId
import uniffi.bookshelf_core.normalizeServerUrl
import uniffi.bookshelf_core.serverDisplayName

@Composable
fun ScreenTitle(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.headlineLarge,
        fontWeight = FontWeight.Bold,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp),
    )
}

// MARK: Reading Now

@Composable
fun HomeScreen(repository: Repository, nav: Navigator) {
    val servers by repository.servers.collectAsState()
    val entries by repository.entries.collectAsState()
    var shelves by remember { mutableStateOf<List<Pair<ServerConfig, Result<List<Shelf>>>>>(emptyList()) }
    LaunchedEffect(servers) { shelves = repository.homeShelves() }

    if (servers.isEmpty()) {
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center) {
            EmptyState(
                stringResource(R.string.welcome_title),
                stringResource(R.string.welcome_message),
                stringResource(R.string.add_server),
            ) { nav.push(Page.ServerEditor(null)) }
        }
        return
    }
    val serverIds = servers.map { it.id }
    val recent = entries.filter { it.lastOpened != null && !entryIsFinished(it) && it.book.serverId in serverIds }
    LazyColumn(Modifier.fillMaxSize()) {
        item { ScreenTitle(stringResource(R.string.tab_reading_now)) }
        if (recent.isNotEmpty()) {
            item {
                ShelfRow(repository, stringResource(R.string.recently_read), recent.map { it.book }, entries, null, nav::showBook)
            }
        }
        for ((server, result) in shelves) {
            result.onSuccess { list ->
                items(list, key = { it.id }) { shelf ->
                    val title = labelText(shelf.label)
                    ShelfRow(
                        repository,
                        if (servers.size > 1) stringResource(R.string.shelf_on_server, title, serverDisplayName(server)) else title,
                        shelf.books,
                        entries,
                        shelf.more?.let { more -> { nav.push(Page.Catalog(server.id, more)) } },
                        nav::showBook,
                    )
                }
            }
            result.onFailure { error ->
                item {
                    Text(
                        "${serverDisplayName(server)}: ${errorText(error)}",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(16.dp),
                    )
                }
            }
        }
    }
}

// MARK: Library

enum class LibraryFilter(val title: Int) {
    ALL(R.string.filter_all), STARTED(R.string.filter_started), FINISHED(R.string.filter_finished), DOWNLOADED(R.string.filter_downloaded)
}

@Composable
fun LibraryScreen(repository: Repository, nav: Navigator) {
    val entries by repository.entries.collectAsState()
    val downloaded by repository.downloaded.collectAsState()
    val servers by repository.servers.collectAsState()
    var filter by rememberSaveable { mutableStateOf(LibraryFilter.ALL) }
    val ids = servers.map { it.id }
    val shown = entries.filter { it.book.serverId in ids }.filter {
        when (filter) {
            LibraryFilter.ALL -> true
            LibraryFilter.STARTED -> entryIsStarted(it)
            LibraryFilter.FINISHED -> entryIsFinished(it)
            LibraryFilter.DOWNLOADED -> it.book.id in downloaded
        }
    }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(110.dp),
        contentPadding = PaddingValues(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
        modifier = Modifier.fillMaxSize(),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Column {
                Text(stringResource(R.string.tab_library), style = MaterialTheme.typography.headlineLarge, fontWeight = FontWeight.Bold)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                    LibraryFilter.entries.forEach { option ->
                        FilterChip(selected = filter == option, onClick = { filter = option }, label = { Text(stringResource(option.title)) })
                    }
                }
            }
        }
        if (shown.isEmpty()) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                EmptyState(
                    stringResource(R.string.no_books_yet),
                    if (filter == LibraryFilter.ALL) stringResource(R.string.library_empty) else null,
                )
            }
        }
        items(shown, key = { it.book.id }) { entry ->
            BookCard(repository, entry.book, entry, 110.dp) { nav.showBook(entry.book) }
        }
    }
}

// MARK: Catalogs

@Composable
fun CatalogsScreen(repository: Repository, nav: Navigator) {
    val servers by repository.servers.collectAsState()
    LazyColumn(Modifier.fillMaxSize()) {
        item { ScreenTitle(stringResource(R.string.tab_catalogs)) }
        if (servers.isEmpty()) {
            item {
                EmptyState(stringResource(R.string.no_server), stringResource(R.string.no_server_message), stringResource(R.string.settings)) {
                    nav.push(Page.Settings)
                }
            }
        }
        items(servers, key = { it.id }) { server ->
            ListItem(
                headlineContent = { Text(serverDisplayName(server)) },
                supportingContent = { Text(kindText(server.kind)) },
                modifier = Modifier.clickable { nav.push(Page.Catalog(server.id, null)) },
            )
            HorizontalDivider()
        }
    }
}

@Composable
fun CatalogScreen(repository: Repository, nav: Navigator, serverId: String, reference: CatalogRef?) {
    val entries by repository.entries.collectAsState()
    val pages = remember(serverId, reference) { mutableStateListOf<CatalogPage>() }
    var error by remember(serverId, reference) { mutableStateOf<Throwable?>(null) }
    var loading by remember(serverId, reference) { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()

    suspend fun load(ref: CatalogRef?) {
        loading = true
        try {
            pages.add(repository.catalog(serverId, ref))
            error = null
        } catch (e: Exception) {
            error = e
        }
        loading = false
    }
    LaunchedEffect(serverId, reference, attempt) { if (pages.isEmpty()) load(reference) }

    val first = pages.firstOrNull()
    val title = when {
        reference != null -> refTitle(reference)
        first != null -> first.label?.let { labelText(it, first.title) } ?: first.title
        else -> ""
    }
    val folders = pages.flatMap { it.folders }
    val books = pages.flatMap { it.books }
    val next = pages.lastOrNull()?.next

    LazyVerticalGrid(
        columns = GridCells.Adaptive(110.dp),
        contentPadding = PaddingValues(bottom = 24.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.fillMaxSize(),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) { ScreenTitle(title) }
        items(folders, key = { "f" + it.reference.path + it.reference.page }, span = { GridItemSpan(maxLineSpan) }) { folder ->
            Column {
                FolderRow(folder) { nav.push(Page.Catalog(serverId, folder.reference)) }
                HorizontalDivider(Modifier.padding(start = 60.dp))
            }
        }
        items(books, key = { "b" + it.id }) { book ->
            Box(Modifier.padding(horizontal = 8.dp)) {
                BookCard(repository, book, entries.firstOrNull { it.book.id == book.id }, 110.dp) { nav.showBook(book) }
            }
        }
        item(span = { GridItemSpan(maxLineSpan) }) {
            Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                when {
                    loading -> CircularProgressIndicator()
                    error != null -> EmptyState(stringResource(R.string.loading_failed), errorText(error!!), stringResource(R.string.try_again)) {
                        if (pages.isEmpty()) attempt++ else scope.launch { load(next) }
                    }
                    next != null -> OutlinedButton(onClick = { scope.launch { load(next) } }) { Text(stringResource(R.string.load_more)) }
                    folders.isEmpty() && books.isEmpty() -> EmptyState(stringResource(R.string.nothing_here))
                }
            }
        }
    }
}

// MARK: Search

@Composable
fun SearchScreen(repository: Repository, nav: Navigator) {
    val entries by repository.entries.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    var submitted by rememberSaveable { mutableStateOf("") }
    var results by remember { mutableStateOf<List<Pair<ServerConfig, Result<List<Book>>>>>(emptyList()) }
    var loading by remember { mutableStateOf(false) }
    LaunchedEffect(submitted) {
        if (submitted.isBlank()) {
            results = emptyList()
            return@LaunchedEffect
        }
        loading = true
        results = repository.search(submitted)
        loading = false
    }
    val local = repository.searchLibrary(submitted)
    LazyColumn(Modifier.fillMaxSize()) {
        item { ScreenTitle(stringResource(R.string.tab_search)) }
        item {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text(stringResource(R.string.search_hint)) },
                leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { submitted = query.trim() }),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            )
        }
        if (submitted.isBlank()) {
            item { EmptyState(stringResource(R.string.tab_search), stringResource(R.string.search_empty)) }
        } else {
            if (local.isNotEmpty()) {
                item { ShelfRow(repository, stringResource(R.string.in_your_library), local.map { it.book }, entries, null, nav::showBook) }
            }
            for ((server, result) in results) {
                result.onSuccess { books ->
                    if (books.isNotEmpty()) {
                        item(key = server.id) { ShelfRow(repository, serverDisplayName(server), books, entries, null, nav::showBook) }
                    }
                }
                result.onFailure { error ->
                    item { Text("${serverDisplayName(server)}: ${errorText(error)}", Modifier.padding(16.dp)) }
                }
            }
            if (loading) {
                item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
            } else if (local.isEmpty() && results.all { it.second.getOrNull().isNullOrEmpty() }) {
                item { EmptyState(stringResource(R.string.no_results)) }
            }
        }
    }
}

// MARK: Settings

@Composable
fun kindText(kind: ServerKind): String = when (kind) {
    ServerKind.KOMGA -> stringResource(R.string.kind_komga)
    ServerKind.CALIBRE_WEB -> stringResource(R.string.kind_calibre)
    ServerKind.OPDS -> stringResource(R.string.kind_opds)
}

@Composable
fun SettingsScreen(repository: Repository, nav: Navigator) {
    val servers by repository.servers.collectAsState()
    val downloaded by repository.downloaded.collectAsState()
    var size by remember { mutableLongStateOf(0L) }
    var confirm by remember { mutableStateOf(false) }
    var freed by remember { mutableStateOf<Long?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(downloaded) { size = repository.downloadsSize() }

    LazyColumn(Modifier.fillMaxSize()) {
        item { ScreenTitle(stringResource(R.string.settings)) }
        item { SectionHeader(stringResource(R.string.servers)) }
        items(servers, key = { it.id }) { server ->
            ListItem(
                headlineContent = { Text(serverDisplayName(server)) },
                supportingContent = { Text(kindText(server.kind) + (if (server.username.isNotEmpty()) " · ${server.username}" else "")) },
                modifier = Modifier.clickable { nav.push(Page.ServerEditor(server)) },
            )
        }
        item {
            TextButton(onClick = { nav.push(Page.ServerEditor(null)) }, modifier = Modifier.padding(horizontal = 8.dp)) {
                Text(stringResource(R.string.add_server))
            }
            SectionFooter(stringResource(R.string.servers_footer))
        }
        item { SectionHeader(stringResource(R.string.storage)) }
        item {
            ListItem(
                headlineContent = { Text(stringResource(R.string.downloaded_books)) },
                trailingContent = { Text(bytesText(size)) },
            )
            TextButton(onClick = { confirm = true }, modifier = Modifier.padding(horizontal = 8.dp)) {
                Text(stringResource(R.string.delete_all_local), color = MaterialTheme.colorScheme.error)
            }
            freed?.let { SectionFooter(stringResource(R.string.deleted_bytes, bytesText(it))) }
            SectionFooter(stringResource(R.string.storage_footer))
        }
        item { SectionHeader(stringResource(R.string.about)) }
        item {
            ListItem(headlineContent = { Text(stringResource(R.string.version)) }, trailingContent = { Text(appVersion()) })
            ListItem(headlineContent = { Text(stringResource(R.string.core_version)) }, trailingContent = { Text(coreVersion()) })
        }
    }

    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            title = { Text(stringResource(R.string.delete_all_local_question)) },
            text = { Text(stringResource(R.string.delete_all_local_message)) },
            confirmButton = {
                TextButton(onClick = {
                    confirm = false
                    scope.launch {
                        freed = repository.deleteAllLocalFiles()
                        size = repository.downloadsSize()
                    }
                }) { Text(stringResource(R.string.delete_all), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirm = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
fun appVersion(): String {
    val context = androidx.compose.ui.platform.LocalContext.current
    return context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: ""
}

@Composable
fun SectionHeader(text: String) {
    Text(
        text.uppercase(),
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 4.dp),
    )
}

@Composable
fun SectionFooter(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    )
}

@Composable
fun ServerEditorScreen(repository: Repository, nav: Navigator, existing: ServerConfig?) {
    var kind by rememberSaveable { mutableStateOf(existing?.kind ?: ServerKind.KOMGA) }
    var name by rememberSaveable { mutableStateOf(existing?.name ?: "") }
    var url by rememberSaveable { mutableStateOf(existing?.baseUrl ?: "") }
    var user by rememberSaveable { mutableStateOf(existing?.username ?: "") }
    var secret by rememberSaveable { mutableStateOf(existing?.let { repository.secret(it.id) } ?: "") }
    var apiKey by rememberSaveable { mutableStateOf(existing?.usesApiKey ?: false) }
    var kosyncUrl by rememberSaveable { mutableStateOf(existing?.kosyncUrl ?: "") }
    var kosyncUser by rememberSaveable { mutableStateOf(existing?.kosyncUser ?: "") }
    var kosyncPassword by rememberSaveable { mutableStateOf(existing?.let { repository.kosyncSecret(it.id) } ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    var failure by remember { mutableStateOf<Throwable?>(null) }
    var saving by remember { mutableStateOf(false) }
    var confirmRemove by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val invalidAddress = stringResource(R.string.invalid_address)

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item { ScreenTitle(stringResource(if (existing == null) R.string.add_server else R.string.edit_server)) }
        item {
            SectionHeader(stringResource(R.string.kind))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(horizontal = 16.dp)) {
                ServerKind.entries.forEach { option ->
                    FilterChip(selected = kind == option, onClick = { kind = option }, label = { Text(kindText(option)) })
                }
            }
        }
        item {
            SectionHeader(stringResource(R.string.address))
            Field(name, { name = it }, stringResource(R.string.name_optional))
            Field(url, { url = it }, kindHint(kind), KeyboardType.Uri)
            SectionFooter(
                stringResource(
                    when (kind) {
                        ServerKind.KOMGA -> R.string.hint_komga
                        ServerKind.CALIBRE_WEB -> R.string.hint_calibre
                        ServerKind.OPDS -> R.string.hint_opds
                    },
                ),
            )
        }
        item {
            SectionHeader(stringResource(R.string.username))
            if (kind == ServerKind.KOMGA) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.use_api_key), Modifier.weight(1f))
                    Switch(checked = apiKey, onCheckedChange = { apiKey = it })
                }
            }
            if (!(kind == ServerKind.KOMGA && apiKey)) Field(user, { user = it }, stringResource(R.string.username))
            Field(secret, { secret = it }, stringResource(if (kind == ServerKind.KOMGA && apiKey) R.string.api_key else R.string.password), KeyboardType.Password, secure = true)
        }
        if (kind != ServerKind.KOMGA) {
            item {
                SectionHeader(stringResource(R.string.kosync))
                Field(kosyncUrl, { kosyncUrl = it }, "https://server/kosync", KeyboardType.Uri)
                Field(kosyncUser, { kosyncUser = it }, stringResource(R.string.username))
                Field(kosyncPassword, { kosyncPassword = it }, stringResource(R.string.password), KeyboardType.Password, secure = true)
                SectionFooter(stringResource(R.string.kosync_hint))
            }
        }
        item {
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp)) }
            failure?.let { Text(stringResource(R.string.connection_failed, errorText(it)), color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp)) }
            Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton(onClick = nav::pop) { Text(stringResource(R.string.cancel)) }
                Button(enabled = !saving, onClick = {
                    error = null
                    failure = null
                    val base = normalizeServerUrl(url)
                    val sync = kosyncUrl.takeIf { it.isNotBlank() }?.let { normalizeServerUrl(it) }
                    if (base == null || (kosyncUrl.isNotBlank() && sync == null)) {
                        error = invalidAddress
                        return@Button
                    }
                    val server = ServerConfig(
                        id = existing?.id ?: newServerId(),
                        kind = kind,
                        name = name.trim(),
                        baseUrl = base,
                        username = if (kind == ServerKind.KOMGA && apiKey) "" else user.trim(),
                        usesApiKey = kind == ServerKind.KOMGA && apiKey,
                        kosyncUrl = if (kind == ServerKind.KOMGA) null else sync,
                        kosyncUser = if (kind == ServerKind.KOMGA || sync == null) null else kosyncUser.trim(),
                    )
                    saving = true
                    scope.launch {
                        try {
                            repository.saveServer(server, secret, kosyncPassword.takeIf { sync != null })
                            nav.pop()
                        } catch (e: Exception) {
                            failure = e
                        }
                        saving = false
                    }
                }) { Text(stringResource(R.string.save)) }
                if (saving) CircularProgressIndicator(Modifier.padding(start = 8.dp))
            }
            if (existing != null) {
                TextButton(onClick = { confirmRemove = true }, modifier = Modifier.padding(horizontal = 8.dp)) {
                    Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }

    if (confirmRemove && existing != null) {
        AlertDialog(
            onDismissRequest = { confirmRemove = false },
            title = { Text(stringResource(R.string.remove_server_question)) },
            text = { Text(stringResource(R.string.remove_server_message)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmRemove = false
                    scope.launch {
                        repository.removeServer(existing)
                        nav.pop()
                    }
                }) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmRemove = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

fun kindHint(kind: ServerKind) = when (kind) {
    ServerKind.KOMGA -> "https://komga.example.com"
    ServerKind.CALIBRE_WEB -> "https://calibre.example.com"
    ServerKind.OPDS -> "https://example.com/opds"
}

@Composable
private fun Field(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    type: KeyboardType = KeyboardType.Text,
    secure: Boolean = false,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = type, autoCorrectEnabled = false),
        visualTransformation = if (secure) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
    )
}

