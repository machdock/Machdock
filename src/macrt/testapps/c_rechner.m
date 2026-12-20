// Test app C: small calculator using NSApplicationMain (+ delegate protocol discovery),
// several buttons, an editable text field and an alert (MRC).
#import <Cocoa/Cocoa.h>
#include <stdio.h>

@interface Rechner : NSObject <NSApplicationDelegate, NSWindowDelegate> {
    NSWindow *window;
    NSTextField *input;
    NSTextField *display;
    double acc;
    char op;
}
@end

@implementation Rechner
- (NSButton *)button:(NSString *)title x:(CGFloat)x y:(CGFloat)y action:(SEL)a in:(NSView *)v {
    NSButton *b = [NSButton buttonWithTitle:title target:self action:a];
    b.frame = NSMakeRect(x, y, 64, 32);
    [v addSubview:b];
    return b;
}
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    NSMenu *bar = [[[NSMenu alloc] initWithTitle:@""] autorelease];
    NSMenuItem *appItem = [[[NSMenuItem alloc] initWithTitle:@"" action:NULL keyEquivalent:@""] autorelease];
    NSMenu *m = [[[NSMenu alloc] initWithTitle:@"Rechner"] autorelease];
    [m addItemWithTitle:@"Rechner beenden" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = m;
    [bar addItem:appItem];
    NSMenuItem *editItem = [[[NSMenuItem alloc] initWithTitle:@"Bearbeiten" action:NULL keyEquivalent:@""] autorelease];
    NSMenu *edit = [[[NSMenu alloc] initWithTitle:@"Bearbeiten"] autorelease];
    [edit addItemWithTitle:@"Zurücksetzen" action:@selector(clear:) keyEquivalent:@"r"];
    [edit addItemWithTitle:@"Info …" action:@selector(info:) keyEquivalent:@"i"];
    editItem.submenu = edit;
    [bar addItem:editItem];
    [NSApp setMainMenu:bar];

    window = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 300, 220)
                                         styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
                                           backing:NSBackingStoreBuffered
                                             defer:NO];
    window.title = @"Rechner";
    window.delegate = self;
    NSView *v = window.contentView;

    display = [[NSTextField labelWithString:@"0"] retain];
    display.font = [NSFont monospacedDigitSystemFontOfSize:22 weight:NSFontWeightBold];
    display.alignment = NSTextAlignmentRight;
    display.frame = NSMakeRect(20, 172, 260, 30);
    display.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
    [v addSubview:display];

    input = [[NSTextField textFieldWithString:@""] retain];
    input.placeholderString = @"Zahl eingeben";
    input.frame = NSMakeRect(20, 136, 260, 24);
    input.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
    input.target = self;
    input.action = @selector(enter:);
    [v addSubview:input];

    [self button:@"+" x:20 y:90 action:@selector(plus:) in:v];
    [self button:@"−" x:86 y:90 action:@selector(minus:) in:v];
    [self button:@"×" x:152 y:90 action:@selector(times:) in:v];
    [self button:@"÷" x:218 y:90 action:@selector(divide:) in:v];
    [self button:@"=" x:20 y:50 action:@selector(equals:) in:v];
    [self button:@"C" x:86 y:50 action:@selector(clear:) in:v];
    NSButton *check = [NSButton checkboxWithTitle:@"Ganzzahlig" target:self action:@selector(equals:)];
    check.frame = NSMakeRect(156, 54, 120, 22);
    check.tag = 7;
    [v addSubview:check];

    [window center];
    [window makeKeyAndOrderFront:self];
}
- (void)show:(double)x {
    NSButton *check = (NSButton *)[window.contentView viewWithTag:7];
    if (check.state == NSControlStateValueOn) x = (double)(long long)x;
    display.doubleValue = x;
}
- (void)apply {
    double x = input.doubleValue;
    switch (op) {
    case '+': acc += x; break;
    case '-': acc -= x; break;
    case '*': acc *= x; break;
    case '/': acc = x == 0 ? 0 : acc / x; break;
    default: acc = x;
    }
    input.stringValue = @"";
    [self show:acc];
}
- (void)enter:(id)s { [self apply]; op = 0; }
- (void)plus:(id)s { [self apply]; op = '+'; }
- (void)minus:(id)s { [self apply]; op = '-'; }
- (void)times:(id)s { [self apply]; op = '*'; }
- (void)divide:(id)s { [self apply]; op = '/'; }
- (void)equals:(id)s {
    if (input.stringValue.length) [self apply];
    op = 0;
    [self show:acc];
    printf("Ergebnis: %s\n", display.stringValue.UTF8String);
}
- (void)clear:(id)s { acc = 0; op = 0; input.stringValue = @""; [self show:0]; }
- (void)info:(id)s {
    NSAlert *a = [[[NSAlert alloc] init] autorelease];
    a.messageText = @"Rechner";
    a.informativeText = [NSString stringWithFormat:@"Aktueller Wert: %@", display.stringValue];
    [a addButtonWithTitle:@"OK"];
    [a runModal];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)app { return YES; }
- (void)windowWillClose:(NSNotification *)n { printf("Fenster wird geschlossen\n"); }
- (void)applicationWillTerminate:(NSNotification *)n { printf("Programmende\n"); }
@end

int main(int argc, const char *argv[]) {
    return NSApplicationMain(argc, argv);
}
