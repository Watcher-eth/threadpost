#import <AppKit/AppKit.h>

// Main-thread UI only. Return an owned copy, or NULL for cancellation.
char *collab_dialog(const char *buttons, const char *message) {
    @autoreleasepool {
        if (!NSApp) {
            [NSApplication sharedApplication];
            [NSApp finishLaunching];
        }
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp activateIgnoringOtherApps:YES];
        NSString *kind = @(buttons);
        if ([kind isEqual:@"folder"]) {
            NSOpenPanel *panel = [NSOpenPanel openPanel];
            panel.canChooseDirectories = YES;
            panel.canCreateDirectories = YES;
            panel.prompt = @"Use Folder";
            panel.canChooseFiles = NO;
            panel.message = @(message);
            return [panel runModal] == NSModalResponseOK ? strdup(panel.URL.fileSystemRepresentation) : NULL;
        }
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"Collab";
        alert.informativeText = @(message);
        NSTextField *field = nil;
        if ([kind isEqual:@"text"]) {
            NSRect frame = NSMakeRect(0,0,320,26);
            field = [[NSTextField alloc] initWithFrame:frame];
            alert.accessoryView = field;
            alert.window.initialFirstResponder = field;
            kind = @"Continue|Cancel";
            {
                NSMenu *bar = [NSMenu new];
                [bar addItem:[NSMenuItem new]];
                NSMenuItem *edit = [NSMenuItem new];
                [bar addItem:edit];
                edit.submenu = [[NSMenu alloc] initWithTitle:@"Edit"];
                [edit.submenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
                [edit.submenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
                NSApp.mainMenu = bar;
            }
        }
        BOOL secret = [kind isEqual:@"private"];
        if (secret) kind = @"Paste invite|Cancel";
        NSArray *labels = [kind componentsSeparatedByString:@"|"];
        for (NSString *label in labels) [alert addButtonWithTitle:label];
        NSInteger n = [alert runModal] - NSAlertFirstButtonReturn;
        if (n < 0 || n >= (NSInteger)labels.count || [labels[n] isEqual:@"Cancel"]) return NULL;
        if (secret) {
            NSString *link = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
            return strdup(link.UTF8String ?: "");
        }
        NSString *answer = field ? field.stringValue : labels[n];
        return strdup(answer.UTF8String);
    }
}

// The adapter runs from Collab.app. Never initialize Notification Center in
// an unbundled process and never pass provider or channel data into macOS.
#import <UserNotifications/UserNotifications.h>

bool collab_allow_alert(void) {
    @autoreleasepool {
        if (![NSBundle.mainBundle.bundleIdentifier isEqual:@"org.collabcore.setup"]) return false;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block BOOL allowed = NO;
        [UNUserNotificationCenter.currentNotificationCenter
            requestAuthorizationWithOptions:UNAuthorizationOptionAlert
            completionHandler:^(BOOL granted, NSError *error) {
                allowed = granted && !error;
                dispatch_semaphore_signal(done);
            }];
        return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_SEC)) == 0 && allowed;
    }
}

void collab_reply_alert(void) {
    @autoreleasepool {
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = @"Collab";
        content.body = @"A reply is ready. Open your shared chat to read it.";
        UNNotificationRequest *request = [UNNotificationRequest
            requestWithIdentifier:NSUUID.UUID.UUIDString content:content trigger:nil];
        [UNUserNotificationCenter.currentNotificationCenter
            addNotificationRequest:request withCompletionHandler:nil];
    }
}
