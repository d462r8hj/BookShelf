package de.raphaelhenkel.bookshelf

import android.app.Application
import de.raphaelhenkel.bookshelf.core.Repository

class BookShelfApp : Application() {
    lateinit var repository: Repository
        private set

    override fun onCreate() {
        super.onCreate()
        repository = Repository(this)
    }
}
