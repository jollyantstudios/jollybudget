package com.jollyant.jollybudget

import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.plugin.common.BinaryMessenger

/** Stands in for Google Drive sign-in in builds with GOOGLE=false, where the app hides Drive. */
class DriveAuthorization(@Suppress("UNUSED_PARAMETER") activity: FlutterFragmentActivity) {
    fun register(@Suppress("UNUSED_PARAMETER") messenger: BinaryMessenger) {}

    fun cancel() {}
}
