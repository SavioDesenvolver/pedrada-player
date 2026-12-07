package com.pedrada.player.data

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase

@Database(entities = [TrackEntity::class], version = 1, exportSchema = false)
abstract class PedradaDatabase : RoomDatabase() {
    abstract fun trackDao(): TrackDao

    companion object {
        fun build(context: Context): PedradaDatabase =
            Room.databaseBuilder(context, PedradaDatabase::class.java, "pedrada.db")
                .fallbackToDestructiveMigration()
                .build()
    }
}
