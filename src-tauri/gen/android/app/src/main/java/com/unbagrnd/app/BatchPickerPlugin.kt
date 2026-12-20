package com.unbagrnd.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import androidx.activity.result.ActivityResult
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray

@TauriPlugin
class BatchPickerPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun pickFolder(invoke: Invoke) {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
      addFlags(Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)
    }
    startActivityForResult(intent, invoke, "onFolderPicked")
  }

  @ActivityCallback
  fun onFolderPicked(invoke: Invoke, result: ActivityResult) {
    val data = result.data
    val treeUri: Uri? = data?.data
    if (result.resultCode != Activity.RESULT_OK || treeUri == null) {
      invoke.resolve(JSObject().apply { put("files", JSONArray()) })
      return
    }

    try {
      activity.contentResolver.takePersistableUriPermission(
        treeUri,
        Intent.FLAG_GRANT_READ_URI_PERMISSION
      )
      val treeId = DocumentsContract.getTreeDocumentId(treeUri)
      val children = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, treeId)
      val projection = arrayOf(
        DocumentsContract.Document.COLUMN_DOCUMENT_ID,
        DocumentsContract.Document.COLUMN_MIME_TYPE,
        DocumentsContract.Document.COLUMN_DISPLAY_NAME
      )
      val files = JSONArray()
      activity.contentResolver.query(children, projection, null, null, null)?.use { cursor ->
        val idCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
        val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
        val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
        while (cursor.moveToNext()) {
          val mime = cursor.getString(mimeCol) ?: ""
          if (mime.startsWith("image/")) {
            val documentId = cursor.getString(idCol)
            val uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, documentId)
            files.put(uri.toString())
          }
        }
      }
      invoke.resolve(JSObject().apply { put("files", files) })
    } catch (e: Exception) {
      invoke.reject(e.message ?: "could not read selected folder")
    }
  }
}
