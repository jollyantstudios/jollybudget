package com.jollyant.jollybudget

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import com.dropbox.core.DbxRequestConfig
import com.dropbox.core.android.Auth
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterFragmentActivity() {
    private var dropboxAuthorization: MethodChannel.Result? = null

    // The standard build signs in to Google Drive here; the one without Google libraries can't.
    private val drive = DriveAuthorization(this)

    override fun onResume() {
        super.onResume()
        val result = dropboxAuthorization ?: return
        dropboxAuthorization = null
        val credential = Auth.getDbxCredential()
        if (credential == null) {
            result.success(null)
        } else {
            result.success(mapOf(
                "appKey" to credential.appKey,
                "accessToken" to credential.accessToken,
                "refreshToken" to credential.refreshToken,
                "expiresAt" to credential.expiresAt,
            ))
        }
    }

    override fun onDestroy() {
        dropboxAuthorization?.success(null)
        dropboxAuthorization = null
        drive.cancel()
        super.onDestroy()
    }

    private fun authorizeDropbox(appKey: String?, scopes: List<String>?, result: MethodChannel.Result) {
        if (appKey.isNullOrEmpty() || scopes.isNullOrEmpty() || dropboxAuthorization != null) {
            result.error("dropbox_auth_unavailable", "Could not start Dropbox authorization.", null)
            return
        }
        dropboxAuthorization = result
        try {
            Auth.startOAuth2PKCE(this, appKey, DbxRequestConfig("JollyBudgetMobile"), scopes)
        } catch (_: RuntimeException) {
            dropboxAuthorization = null
            result.error("dropbox_auth_unavailable", "Could not open Dropbox authorization.", null)
        }
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        drive.register(flutterEngine.dartExecutor.binaryMessenger)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "com.jollyant.jollybudget/dropbox")
            .setMethodCallHandler { call, result ->
                if (call.method == "authorizeDropbox") {
                    authorizeDropbox(call.argument("appKey"), call.argument("scopes"), result)
                    return@setMethodCallHandler
                }
                if (call.method != "openAuthorization") {
                    result.notImplemented()
                    return@setMethodCallHandler
                }
                val url = call.arguments as? String
                val uri = url?.let(Uri::parse)
                if (uri?.scheme != "https" || when (uri.host) {
                    "www.dropbox.com" -> uri.path != "/oauth2/authorize"
                    "oauth.yandex.com" -> uri.path != "/authorize"
                    else -> true
                }) {
                    result.success(false)
                    return@setMethodCallHandler
                }
                val intent = Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
                try {
                    startActivity(intent)
                    result.success(true)
                } catch (_: ActivityNotFoundException) {
                    result.success(false)
                }
            }
    }
}
