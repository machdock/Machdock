// Test app B: "Hallo Fenster" – window with label, button and a Quit menu item (ARC).
#import <Cocoa/Cocoa.h>

@interface AppDelegate : NSObject <NSApplicationDelegate>
@property (strong) NSWindow *window;
@property (strong) NSTextField *label;
@property int clicks;
@end

@implementation AppDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenuItem *appItem = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:@"Hallo Fenster"];
    [appMenu addItemWithTitle:@"Über Hallo Fenster" action:@selector(orderFrontStandardAboutPanel:) keyEquivalent:@""];
    [appMenu addItem:[NSMenuItem separatorItem]];
    [appMenu addItemWithTitle:@"Hallo Fenster beenden" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;
    [bar addItem:appItem];
    NSApp.mainMenu = bar;

    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 160)
                                              styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    self.window.title = @"Hallo von macOS";
    NSView *content = self.window.contentView;

    self.label = [NSTextField labelWithString:@"Noch nicht geklickt"];
    self.label.font = [NSFont systemFontOfSize:15];
    self.label.frame = NSMakeRect(20, 100, 320, 24);
    [content addSubview:self.label];

    NSButton *button = [NSButton buttonWithTitle:@"Klick mich" target:self action:@selector(clicked:)];
    button.frame = NSMakeRect(20, 40, 140, 32);
    button.keyEquivalent = @"\r";
    [content addSubview:button];

    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}
- (void)clicked:(id)sender {
    self.clicks++;
    self.label.stringValue = [NSString stringWithFormat:@"Geklickt: %d", self.clicks];
    NSLog(@"Knopf %@ gedrückt (%d)", [sender title], self.clicks);
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)app {
    return YES;
}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        AppDelegate *delegate = [AppDelegate new];
        app.delegate = delegate;
        [app run];
    }
    return 0;
}
