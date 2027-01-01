#import <AppKit/AppKit.h>
#import <objc/runtime.h>

extern void jolly_budget_open_document(const char *path);

static void openURLs(id receiver, SEL selector, NSApplication *app, NSArray<NSURL *> *urls) {
    (void)receiver;
    (void)selector;
    (void)app;
    for (NSURL *url in urls) {
        if (url.isFileURL) {
            jolly_budget_open_document(url.fileSystemRepresentation);
        }
    }
}

static void openFiles(id receiver, SEL selector, NSApplication *app, NSArray<NSString *> *paths) {
    (void)receiver;
    (void)selector;
    for (NSString *path in paths) {
        jolly_budget_open_document(path.fileSystemRepresentation);
    }
    [app replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
}

void jolly_budget_register_document_receiver(void) {
    [NSNotificationCenter.defaultCenter
        addObserverForName:NSApplicationWillFinishLaunchingNotification
        object:nil
        queue:nil
        usingBlock:^(NSNotification *notification) {
            NSApplication *app = notification.object;
            id delegate = app.delegate;
            if (!delegate) return;

            // Keep winit's delegate and add the two document callbacks before
            // AppKit delivers the pending Finder event on a cold launch.
            Class type = object_getClass(delegate);
            class_addMethod(type, @selector(application:openURLs:), (IMP)openURLs, "v@:@@");
            class_addMethod(type, @selector(application:openFiles:), (IMP)openFiles, "v@:@@");
            app.delegate = nil;
            app.delegate = delegate;
        }];
}
