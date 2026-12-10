package de.raphaelhenkel.bookshelf.ui

import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.filled.LibraryBooks
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.AutoStories
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.Business
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Collections
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.LocalFireDepartment
import androidx.compose.material.icons.filled.People
import androidx.compose.material.icons.filled.RadioButtonUnchecked
import androidx.compose.material.icons.filled.Sell
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SortByAlpha
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.ViewModule
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil.compose.SubcomposeAsyncImage
import coil.request.ImageRequest
import de.raphaelhenkel.bookshelf.R
import de.raphaelhenkel.bookshelf.core.Repository
import uniffi.bookshelf_core.Book
import uniffi.bookshelf_core.CatalogFolder
import uniffi.bookshelf_core.CatalogRef
import uniffi.bookshelf_core.CoreException
import uniffi.bookshelf_core.Label
import uniffi.bookshelf_core.LibraryEntry
import uniffi.bookshelf_core.entryIsFinished
import uniffi.bookshelf_core.entryProgress

val Orange = Color(0xFFFF8A2A)

@Composable
fun BookShelfTheme(content: @Composable () -> Unit) {
    val scheme = if (isSystemInDarkTheme()) {
        darkColorScheme(primary = Orange, secondary = Orange, background = Color.Black, surface = Color(0xFF111111))
    } else {
        lightColorScheme(primary = Color(0xFFE8650A), secondary = Orange)
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

// MARK: Text

@Composable
fun labelText(label: Label, title: String = ""): String = when (label) {
    Label.CONTINUE_READING -> stringResource(R.string.label_continue_reading)
    Label.ON_DECK -> stringResource(R.string.label_on_deck)
    Label.RECENTLY_ADDED -> stringResource(R.string.label_recently_added)
    Label.DISCOVER -> stringResource(R.string.label_discover)
    Label.SERIES -> stringResource(R.string.label_series)
    Label.BOOKS -> stringResource(R.string.label_books)
    Label.ALL_BOOKS_IN -> stringResource(R.string.label_all_books_in, title)
    Label.COLLECTIONS -> stringResource(R.string.label_collections)
    Label.READING_LISTS -> stringResource(R.string.label_reading_lists)
}

@Composable
fun refTitle(ref: CatalogRef): String = ref.label?.let { labelText(it, ref.title) } ?: ref.title

@Composable
fun errorText(error: Throwable): String = when (error) {
    is CoreException.Network -> stringResource(R.string.error_network, error.detail)
    is CoreException.Unauthorized -> stringResource(R.string.error_unauthorized)
    is CoreException.Forbidden -> stringResource(R.string.error_forbidden)
    is CoreException.NotFound -> stringResource(R.string.error_not_found, error.path)
    is CoreException.Server -> stringResource(R.string.error_server, error.status.toInt())
    is CoreException.UnexpectedStatus -> stringResource(R.string.error_status, error.status.toInt())
    is CoreException.Parse -> stringResource(R.string.error_parse)
    is CoreException.CalibreLogin -> stringResource(R.string.error_calibre_login)
    is CoreException.ReadState -> stringResource(R.string.error_read_state)
    is CoreException.Invalid -> stringResource(R.string.error_invalid, error.detail)
    is CoreException.Io -> stringResource(R.string.error_io, error.detail)
    is IllegalStateException -> stringResource(R.string.error_no_file)
    else -> error.localizedMessage ?: error.javaClass.simpleName
}

@Composable
fun seriesLine(book: Book): String? {
    val series = book.series ?: return null
    val index = book.seriesIndex
    return if (index.isNullOrBlank()) series else stringResource(R.string.series_line, series, index)
}

@Composable
fun bytesText(bytes: Long): String = Formatter.formatShortFileSize(LocalContext.current, bytes)

fun percent(value: Double): Int = (value * 100).toInt().coerceIn(0, 100)

fun folderIcon(name: String?): ImageVector = when (name) {
    "book" -> Icons.Filled.AutoStories
    "next" -> Icons.AutoMirrored.Filled.MenuBook
    "sparkles" -> Icons.Filled.AutoAwesome
    "series" -> Icons.Filled.ViewModule
    "books" -> Icons.AutoMirrored.Filled.LibraryBooks
    "collection" -> Icons.Filled.Collections
    "list" -> Icons.AutoMirrored.Filled.List
    "alphabet" -> Icons.Filled.SortByAlpha
    "flame" -> Icons.Filled.LocalFireDepartment
    "shuffle" -> Icons.Filled.Shuffle
    "star" -> Icons.Filled.Star
    "check" -> Icons.Filled.CheckCircle
    "circle" -> Icons.Filled.RadioButtonUnchecked
    "author" -> Icons.Filled.People
    "publisher" -> Icons.Filled.Business
    "tag" -> Icons.Filled.Sell
    "language" -> Icons.Filled.Language
    "file" -> Icons.Filled.Description
    "bookmark" -> Icons.Filled.Bookmark
    else -> Icons.Filled.Folder
}

// MARK: Covers

/** A cover from the server, with the server's credentials; a generated cover when there is none. */
@Composable
fun Cover(repository: Repository, book: Book, modifier: Modifier = Modifier, width: Dp = 120.dp) {
    val context = LocalContext.current
    val shape = RoundedCornerShape(4.dp)
    val box = modifier.width(width).aspectRatio(2f / 3f).clip(shape)
    val url = book.coverUrl
    if (url == null) {
        PlaceholderCover(book, box)
        return
    }
    val request = ImageRequest.Builder(context)
        .data(url)
        .apply { repository.client(book.serverId)?.authHeaders()?.forEach { addHeader(it.name, it.value) } }
        .crossfade(true)
        .build()
    SubcomposeAsyncImage(
        model = request,
        contentDescription = book.title,
        contentScale = ContentScale.Crop,
        modifier = box,
        loading = { PlaceholderCover(book, Modifier.fillMaxSize()) },
        error = { PlaceholderCover(book, Modifier.fillMaxSize()) },
    )
}

@Composable
fun PlaceholderCover(book: Book, modifier: Modifier) {
    val hue = (book.title.hashCode() and 0xff) / 255f * 360f
    val top = Color.hsv(hue, 0.45f, 0.75f)
    val bottom = Color.hsv(hue, 0.55f, 0.45f)
    Box(
        modifier.background(Brush.verticalGradient(listOf(top, bottom))).padding(8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            book.title,
            color = Color.White,
            fontFamily = FontFamily.Serif,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
            maxLines = 4,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.labelLarge,
        )
    }
}

// MARK: Book cards and shelves

@Composable
fun BookCard(
    repository: Repository,
    book: Book,
    entry: LibraryEntry?,
    width: Dp,
    onClick: () -> Unit,
) {
    Column(Modifier.width(width).clickable(onClick = onClick)) {
        Cover(repository, book, width = width)
        Spacer(Modifier.height(6.dp))
        val progress = entry?.let { entryProgress(it) } ?: book.serverProgress ?: 0.0
        val finished = entry?.let { entryIsFinished(it) } ?: (book.serverFinished == true)
        when {
            finished -> Text(stringResource(R.string.badge_read), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            progress > 0.001 -> Text("${percent(progress)} %", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            entry == null -> Text(stringResource(R.string.badge_new), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
            else -> Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
fun ShelfRow(
    repository: Repository,
    title: String,
    books: List<Book>,
    entries: List<LibraryEntry>,
    onMore: (() -> Unit)?,
    onBook: (Book) -> Unit,
) {
    Column(Modifier.padding(vertical = 8.dp)) {
        Row(
            Modifier.fillMaxWidth().then(if (onMore != null) Modifier.clickable(onClick = onMore) else Modifier)
                .padding(horizontal = 16.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            if (onMore != null) Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = stringResource(R.string.more))
        }
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            items(books, key = { it.id }) { book ->
                BookCard(repository, book, entries.firstOrNull { it.book.id == book.id }, 120.dp) { onBook(book) }
            }
        }
    }
}

@Composable
fun FolderRow(folder: CatalogFolder, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(folderIcon(folder.icon), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp))
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(refTitle(folder.reference), style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val subtitle = folder.subtitleLabel?.let { labelText(it) }
                ?: folder.bookCount?.let { pluralStringResource(R.plurals.book_count, it.toInt(), it.toInt()) }
                ?: folder.subtitle
            if (subtitle != null) {
                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun EmptyState(title: String, message: String? = null, action: String? = null, onAction: (() -> Unit)? = null) {
    Column(
        Modifier.fillMaxWidth().padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        if (message != null) {
            Text(message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        if (action != null && onAction != null) Button(onClick = onAction) { Text(action) }
    }
}

@Composable
fun DownloadBar(value: Float) {
    if (value < 0) {
        LinearProgressIndicator(Modifier.fillMaxWidth())
    } else {
        LinearProgressIndicator(progress = { value }, modifier = Modifier.fillMaxWidth())
    }
}
