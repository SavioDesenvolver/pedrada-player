package com.pedrada.player

import android.app.Application
import com.pedrada.player.data.MusicRepository
import com.pedrada.player.data.buildRepository

class PedradaApplication : Application() {
    lateinit var repository: MusicRepository
        private set

    override fun onCreate() {
        super.onCreate()
        repository = buildRepository(this)
    }
}
