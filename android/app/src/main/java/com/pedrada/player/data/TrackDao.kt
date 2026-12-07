package com.pedrada.player.data

import androidx.room.Dao
import androidx.room.Query
import androidx.room.Upsert
import kotlinx.coroutines.flow.Flow

@Dao
interface TrackDao {
    @Query("SELECT * FROM tracks ORDER BY album COLLATE NOCASE, trackNumber, title COLLATE NOCASE")
    fun observeAll(): Flow<List<TrackEntity>>

    @Query("SELECT * FROM tracks ORDER BY album COLLATE NOCASE, trackNumber, title COLLATE NOCASE")
    suspend fun all(): List<TrackEntity>

    @Query("SELECT COUNT(*) FROM tracks")
    suspend fun count(): Int

    @Upsert
    suspend fun upsert(tracks: List<TrackEntity>)

    @Query("DELETE FROM tracks WHERE scannedAt != :stamp")
    suspend fun deleteNotSeen(stamp: Long)

    @Query("DELETE FROM tracks")
    suspend fun clear()
}
