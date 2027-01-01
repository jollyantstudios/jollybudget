import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let iCloudStorage = ICloudStorage()

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "ICloudStorage") {
      iCloudStorage.register(with: registrar.messenger())
    }
    guard let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "DropboxAuthorization") else {
      return
    }
    let channel = FlutterMethodChannel(name: "com.jollyant.jollybudget/dropbox", binaryMessenger: registrar.messenger())
    channel.setMethodCallHandler { call, result in
      guard call.method == "openAuthorization" else {
        result(FlutterMethodNotImplemented)
        return
      }
      guard let value = call.arguments as? String, let url = URL(string: value),
        url.scheme == "https",
        (url.host == "www.dropbox.com" && url.path == "/oauth2/authorize") ||
          (url.host == "oauth.yandex.com" && url.path == "/authorize")
      else {
        result(false)
        return
      }
      UIApplication.shared.open(url, options: [.universalLinksOnly: true]) { opened in
        if opened {
          result(true)
        } else {
          UIApplication.shared.open(url, options: [:]) { result($0) }
        }
      }
    }
  }
}
