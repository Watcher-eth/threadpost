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
        content.body = @"A message is ready. Open your shared chat to read it.";
        UNNotificationRequest *request = [UNNotificationRequest
            requestWithIdentifier:NSUUID.UUID.UUIDString content:content trigger:nil];
        [UNUserNotificationCenter.currentNotificationCenter
            addNotificationRequest:request withCompletionHandler:nil];
    }
}

// A single reusable Finder window. Rust owns navigation, secrets and access rules.
@interface CollabWindow : NSObject <NSWindowDelegate, NSApplicationDelegate>
@property(strong) NSWindow *window;
@property(strong) NSMutableDictionary *inputs;
@property(copy) NSString *action;
@end
static CollabWindow *setupWindow;
@implementation CollabWindow
- (void)finish:(NSButton *)button {
    self.action = button.title;
    [NSApp stopModal];
}
- (BOOL)windowShouldClose:(id)sender {
    [NSApp abortModal];
    return NO;
}
- (void)choose:(NSButton *)button {
    NSOpenPanel *p = [NSOpenPanel openPanel];
    p.canChooseFiles = NO;
    p.canChooseDirectories = YES;
    p.canCreateDirectories = YES;
    p.prompt = @"Use Folder";
    if ([p runModal] == NSModalResponseOK) {
        [self.inputs[@"Folder"] setStringValue:p.URL.path];
    }
}
- (void)showURLs:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    // The URL is only a launcher. Never accept credentials or actions from it.
    [self.window makeKeyAndOrderFront:nil];
}
- (NSButton *)button:(NSString *)title action:(SEL)action {
    NSButton *b = [NSButton buttonWithTitle:title target:self action:action];
    b.bezelStyle = NSBezelStyleRounded;
    return b;
}
- (NSString *)show:(NSDictionary *)page {
    self.inputs = [NSMutableDictionary dictionary];
    self.action = nil;
    NSStackView *stack = [NSStackView stackViewWithViews:@[]];
    stack.orientation = NSUserInterfaceLayoutOrientationVertical;
    stack.alignment = NSLayoutAttributeLeading;
    stack.spacing = 14;
    NSTextField *title = [NSTextField labelWithString:page[@"title"]];
    title.font = [NSFont systemFontOfSize:23 weight:NSFontWeightSemibold];
    [stack addArrangedSubview:title];
    NSTextField *note = [NSTextField wrappingLabelWithString:page[@"note"]];
    note.textColor = NSColor.secondaryLabelColor;
    note.preferredMaxLayoutWidth = 448;
    note.selectable = YES;
    [note.widthAnchor constraintEqualToConstant:448].active = YES;
    [stack addArrangedSubview:note];
    for (NSArray *field in page[@"fields"]) {
        NSString *name = field[0];
        NSControl *control;
        if ([field[1] isKindOfClass:NSArray.class]) {
            NSPopUpButton *menu = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
            [menu addItemsWithTitles:field[1]];
            control = menu;
        } else if ([field[1] isEqual:@"folder"]) {
            NSTextField *path = [NSTextField textFieldWithString:@""];
            path.placeholderString = @"Paste a folder path or browse";
            path.maximumNumberOfLines = 1;
            path.lineBreakMode = NSLineBreakByTruncatingHead;
            control = path;
        } else if ([field[1] isEqual:@"check"]) {
            control = [NSButton checkboxWithTitle:field[2] target:nil action:nil];
        } else {
            NSTextField *input = [NSTextField textFieldWithString:@""];
            input.placeholderString = field[1];
            input.maximumNumberOfLines = 1;
            control = input;
        }
        control.accessibilityLabel = name;
        self.inputs[name] = control;
        NSTextField *label = [NSTextField labelWithString:name];
        [label.widthAnchor constraintEqualToConstant:110].active = YES;
        BOOL folder = [name isEqual:@"Folder"];
        [control.widthAnchor constraintEqualToConstant:folder ? 224 : 324].active = YES;
        NSStackView *row = [NSStackView stackViewWithViews:@[label,control]];
        if (folder) [row addArrangedSubview:[self button:@"Browse…" action:@selector(choose:)]];
        row.spacing = 14;
        [stack addArrangedSubview:row];
    }
    NSStackView *actions = [NSStackView stackViewWithViews:@[]];
    for (NSString *label in page[@"buttons"]) {
        NSButton *b = [self button:label action:@selector(finish:)];
        if (actions.arrangedSubviews.count == 0) b.bezelColor = NSColor.controlAccentColor;
        [actions addArrangedSubview:b];
    }
    [stack addArrangedSubview:actions];
    NSView *body = [NSView new];
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    [body addSubview:stack];
    [stack.topAnchor constraintEqualToAnchor:body.topAnchor constant:24].active = YES;
    [stack.leadingAnchor constraintEqualToAnchor:body.leadingAnchor constant:26].active = YES;
    self.window.contentView = body;
    [self.window setContentSize:NSMakeSize(MAX(500,stack.fittingSize.width+52),stack.fittingSize.height+54)];
    if (!self.window.visible) [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp runModalForWindow:self.window];
    if (!self.action) return nil;
    NSMutableDictionary *answer = [@{@"action":self.action} mutableCopy];
    for (NSString *key in self.inputs) {
        id c = self.inputs[key];
        if ([c isKindOfClass:NSPopUpButton.class]) answer[key] = [c titleOfSelectedItem] ?: @"";
        else if ([c isKindOfClass:NSButton.class])
            answer[key] = @([c state] == NSControlStateValueOn);
        else answer[key] = [c stringValue];
    }
    NSData *data = [NSJSONSerialization dataWithJSONObject:answer options:0 error:nil];
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}
@end

char *collab_page(const char *json) {
    @autoreleasepool {
        if (!setupWindow) {
            [NSApplication sharedApplication];
            setupWindow = [CollabWindow new];
            [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
            [NSAppleEventManager.sharedAppleEventManager setEventHandler:setupWindow andSelector:@selector(showURLs:reply:) forEventClass:kInternetEventClass andEventID:kAEGetURL];
            [NSApp finishLaunching];
            NSMenu *bar = [NSMenu new];
            [bar addItem:[NSMenuItem new]];
            NSMenuItem *edit = [NSMenuItem new];
            [bar addItem:edit];
            edit.submenu = [[NSMenu alloc] initWithTitle:@"Edit"];
            [edit.submenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
            [edit.submenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
            NSApp.mainMenu = bar;
            setupWindow.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,500,310) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
            setupWindow.window.title = @"Collab";
            setupWindow.window.delegate = setupWindow;
            [NSApp activateIgnoringOtherApps:YES];
        }
        if (!strcmp(json,"paste")) {
            NSString *s = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
            return s && s.length < 4096 ? strdup(s.UTF8String) : NULL;
        }
        NSDictionary *page = [NSJSONSerialization JSONObjectWithData:[@(json) dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
        NSString *answer = [setupWindow show:page];
        return answer ? strdup(answer.UTF8String) : NULL;
    }
}
