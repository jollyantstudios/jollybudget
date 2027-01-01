package com.jollyant.jollybudget

import android.accounts.Account
import android.accounts.AccountManager
import android.app.Activity
import android.content.Context
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.Scope
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/** Signs in to Google Drive with Google Play services. Left out of builds with GOOGLE=false. */
class DriveAuthorization(private val activity: FlutterFragmentActivity) {
    private var pending: MethodChannel.Result? = null

    // Google keeps an app authorized until access is revoked for the whole project, which would
    // sign out the desktop app too. Signing out here is remembered on this device instead, with
    // no call to Google's library: microG answers its newer ones with an update dialog.
    private var driveSignedOut: Boolean
        get() = activity.getPreferences(Context.MODE_PRIVATE).getBoolean("driveSignedOut", false)
        set(value) = activity.getPreferences(Context.MODE_PRIVATE).edit().putBoolean("driveSignedOut", value).apply()

    // The account picked for Google Drive, used for every later request.
    private var driveAccount: Account?
        get() = activity.getPreferences(Context.MODE_PRIVATE).getString("driveAccount", null)
            ?.let { Account(it, GOOGLE_ACCOUNT) }
        set(value) = activity.getPreferences(Context.MODE_PRIVATE).edit()
            .putString("driveAccount", value?.name).apply()

    // The account being signed in to; kept only once Google has authorized it.
    private var driveCandidate: Account? = null

    // Android's own picker: the one in Google's library is ignored by microG, which stands in
    // for Google Play services on phones without them.
    private val driveAccountChoice = activity.registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { response ->
        val name = response.data?.getStringExtra(AccountManager.KEY_ACCOUNT_NAME)
        if (response.resultCode == Activity.RESULT_OK && name != null) {
            authorizeDrive(Account(name, GOOGLE_ACCOUNT), silent = false)
        } else {
            pending?.success(null)
            pending = null
        }
    }

    private fun authorizeDrive(account: Account?, silent: Boolean) {
        driveCandidate = account
        val request = AuthorizationRequest.builder().setRequestedScopes(
            listOf(Scope("https://www.googleapis.com/auth/drive.file"))
        ).apply { if (account != null) setAccount(account) }.build()
        Identity.getAuthorizationClient(activity).authorize(request)
            .addOnSuccessListener { authorization ->
                val consent = authorization.pendingIntent
                if (consent == null) {
                    pending?.success(driveAuthorized(authorization.accessToken))
                    pending = null
                } else if (silent) {
                    pending?.success(null)
                    pending = null
                } else {
                    driveConsent.launch(IntentSenderRequest.Builder(consent).build())
                }
            }
            .addOnFailureListener {
                pending?.error(
                    "drive_auth_failed", "Google Drive authorization failed.", null
                )
                pending = null
            }
    }

    private fun driveAuthorized(token: String?): String? {
        if (token != null) {
            driveSignedOut = false
            driveCandidate?.let { driveAccount = it }
        }
        return token
    }

    private val driveConsent = activity.registerForActivityResult(
        ActivityResultContracts.StartIntentSenderForResult()
    ) { response ->
        val result = pending
        pending = null
        try {
            result?.success(
                if (response.resultCode == Activity.RESULT_OK)
                    driveAuthorized(
                        Identity.getAuthorizationClient(activity)
                            .getAuthorizationResultFromIntent(response.data).accessToken
                    )
                else null
            )
        } catch (_: Exception) {
            result?.error("drive_auth_failed", "Google Drive authorization failed.", null)
        }
    }

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, "com.jollyant.jollybudget/drive")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "signOut" -> {
                        driveSignedOut = true
                        driveAccount = null
                        result.success(null)
                    }
                    "google", "googleSelect", "googleSilently" -> {
                        val silent = call.method == "googleSilently"
                        if (pending != null || (silent && driveSignedOut)) {
                            result.success(null)
                            return@setMethodCallHandler
                        }
                        pending = result
                        val account = driveAccount
                        if (!silent && (account == null || call.method == "googleSelect")) {
                            driveAccountChoice.launch(
                                AccountManager.newChooseAccountIntent(
                                    account, null, arrayOf(GOOGLE_ACCOUNT), null, null, null, null
                                )
                            )
                        } else {
                            authorizeDrive(account, silent)
                        }
                    }
                    else -> result.notImplemented()
                }
            }
    }

    /** The activity is going away: answers whoever is still waiting. */
    fun cancel() {
        pending?.success(null)
        pending = null
    }

    private companion object {
        const val GOOGLE_ACCOUNT = "com.google"
    }
}
