package com.jollyant.qrscanner;

import android.app.Activity;
import android.content.Context;

import androidx.annotation.NonNull;
import androidx.annotation.Nullable;

import io.flutter.embedding.engine.plugins.FlutterPlugin;
import io.flutter.embedding.engine.plugins.activity.ActivityAware;
import io.flutter.embedding.engine.plugins.activity.ActivityPluginBinding;
import io.flutter.plugin.common.StandardMessageCodec;
import io.flutter.plugin.platform.PlatformView;
import io.flutter.plugin.platform.PlatformViewFactory;

/** Provides the camera view behind the MobileScanner widget. */
public final class QrScannerPlugin implements FlutterPlugin, ActivityAware {
    private static final String VIEW_TYPE = "com.jollyant.qrscanner/view";

    @Nullable private ActivityPluginBinding activity;

    @Override
    public void onAttachedToEngine(@NonNull FlutterPluginBinding binding) {
        binding.getPlatformViewRegistry().registerViewFactory(
            VIEW_TYPE,
            new PlatformViewFactory(StandardMessageCodec.INSTANCE) {
                @NonNull
                @Override
                public PlatformView create(Context context, int id, @Nullable Object args) {
                    // The camera library reads the screen's rotation from an activity.
                    Activity host = activity == null ? null : activity.getActivity();
                    return new QrScannerView(
                        host == null ? context : host,
                        activity,
                        binding.getBinaryMessenger(),
                        VIEW_TYPE + "/" + id);
                }
            });
    }

    @Override
    public void onDetachedFromEngine(@NonNull FlutterPluginBinding binding) {}

    @Override
    public void onAttachedToActivity(@NonNull ActivityPluginBinding binding) {
        activity = binding;
    }

    @Override
    public void onReattachedToActivityForConfigChanges(@NonNull ActivityPluginBinding binding) {
        activity = binding;
    }

    @Override
    public void onDetachedFromActivityForConfigChanges() {
        activity = null;
    }

    @Override
    public void onDetachedFromActivity() {
        activity = null;
    }
}
