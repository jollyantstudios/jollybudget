package com.jollyant.qrscanner;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.view.View;

import androidx.annotation.NonNull;
import androidx.annotation.Nullable;
import androidx.core.app.ActivityCompat;
import androidx.core.content.ContextCompat;

import com.google.zxing.BarcodeFormat;
import com.journeyapps.barcodescanner.BarcodeView;
import com.journeyapps.barcodescanner.CameraPreview;
import com.journeyapps.barcodescanner.DefaultDecoderFactory;

import java.util.Collections;

import io.flutter.embedding.engine.plugins.activity.ActivityPluginBinding;
import io.flutter.plugin.common.BinaryMessenger;
import io.flutter.plugin.common.MethodChannel;
import io.flutter.plugin.common.PluginRegistry;
import io.flutter.plugin.platform.PlatformView;

/** One camera preview. It asks for the camera, then sends each QR code's text to Flutter. */
final class QrScannerView
    implements PlatformView, PluginRegistry.RequestPermissionsResultListener {
    private static final int CAMERA_REQUEST = 5132;

    private final Context context;
    @Nullable private final ActivityPluginBinding activity;
    private final MethodChannel channel;
    private final BarcodeView camera;
    private boolean asked;
    private boolean disposed;

    QrScannerView(
        @NonNull Context context,
        @Nullable ActivityPluginBinding activity,
        @NonNull BinaryMessenger messenger,
        @NonNull String channelName) {
        this.context = context;
        this.activity = activity;
        if (activity != null) activity.addRequestPermissionsResultListener(this);

        camera = new BarcodeView(context);
        // Flutter draws a texture among its own widgets, but not a surface.
        camera.setUseTextureView(true);
        camera.setDecoderFactory(
            new DefaultDecoderFactory(Collections.singletonList(BarcodeFormat.QR_CODE)));
        camera.addStateListener(new CameraPreview.StateListener() {
            @Override public void previewSized() {}
            @Override public void previewStarted() {}
            @Override public void previewStopped() {}
            @Override public void cameraClosed() {}
            @Override public void cameraError(Exception error) {
                fail();
            }
        });

        channel = new MethodChannel(messenger, channelName);
        camera.decodeContinuous(result -> {
            if (!disposed) channel.invokeMethod("code", result.getText());
        });
        channel.setMethodCallHandler((call, result) -> {
            switch (call.method) {
                case "start":
                    start();
                    result.success(null);
                    break;
                case "stop":
                    camera.pause();
                    result.success(null);
                    break;
                default:
                    result.notImplemented();
            }
        });
    }

    private void start() {
        if (disposed) return;
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA)
            == PackageManager.PERMISSION_GRANTED) {
            camera.resume();
        } else if (asked || activity == null) {
            fail();
        } else {
            asked = true;
            ActivityCompat.requestPermissions(
                activity.getActivity(), new String[] {Manifest.permission.CAMERA}, CAMERA_REQUEST);
        }
    }

    private void fail() {
        if (!disposed) channel.invokeMethod("failed", null);
    }

    @Override
    public boolean onRequestPermissionsResult(
        int requestCode, @NonNull String[] permissions, @NonNull int[] grantResults) {
        if (requestCode != CAMERA_REQUEST) return false;
        start();
        return true;
    }

    @Override
    public View getView() {
        return camera;
    }

    @Override
    public void dispose() {
        disposed = true;
        if (activity != null) activity.removeRequestPermissionsResultListener(this);
        channel.setMethodCallHandler(null);
        camera.stopDecoding();
        camera.pause();
    }
}
