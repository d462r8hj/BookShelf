package de.raphaelhenkel.bookshelf.core

import java.io.IOException
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import uniffi.bookshelf_core.CoreException
import uniffi.bookshelf_core.HttpHeader
import uniffi.bookshelf_core.HttpRequest
import uniffi.bookshelf_core.HttpResponse
import uniffi.bookshelf_core.HttpTransport

/** Sends the Rust core's requests through OkHttp. Keeps no cookies: the core handles them. */
class OkHttpTransport(private val client: OkHttpClient) : HttpTransport {
    private val noRedirects = client.newBuilder().followRedirects(false).followSslRedirects(false).build()

    fun okRequest(request: HttpRequest): Request {
        val contentType = request.headers
            .firstOrNull { it.name.equals("Content-Type", ignoreCase = true) }
            ?.value?.toMediaTypeOrNull()
        val body = request.body?.toRequestBody(contentType)
            ?: if (request.method in setOf("POST", "PUT", "PATCH")) ByteArray(0).toRequestBody(contentType) else null
        val builder = Request.Builder().url(request.url).method(request.method, body)
        request.headers.forEach { builder.header(it.name, it.value) }
        return builder.build()
    }

    override fun send(request: HttpRequest): HttpResponse {
        val http = if (request.followRedirects) client else noRedirects
        try {
            http.newCall(okRequest(request)).execute().use { response ->
                return HttpResponse(
                    status = response.code.toUShort(),
                    url = response.request.url.toString(),
                    headers = response.headers.map { HttpHeader(it.first, it.second) },
                    body = response.body?.bytes() ?: ByteArray(0),
                )
            }
        } catch (e: IOException) {
            throw CoreException.Network(e.message ?: e.javaClass.simpleName)
        } catch (e: IllegalArgumentException) {
            throw CoreException.Invalid(request.url)
        }
    }
}
