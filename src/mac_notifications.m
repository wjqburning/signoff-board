#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#include <stdbool.h>
#import <UserNotifications/UserNotifications.h>

API_AVAILABLE(macos(10.14))
@interface SBNotifications : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation SBNotifications
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completion {
    if (@available(macOS 11.0, *)) {
        completion(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList);
    }
#if __MAC_OS_X_VERSION_MIN_REQUIRED < 110000
    else {
        completion(UNNotificationPresentationOptionAlert);
    }
#endif
}
@end

// Called on the app thread. An unbundled CLI process has no notification identity.
bool sb_setup_notifications(void) {
    if (@available(macOS 10.14, *)) {
        static SBNotifications *delegate;
        if (!NSBundle.mainBundle.bundleIdentifier.length ||
            ![NSBundle.mainBundle.bundleURL.pathExtension isEqualToString:@"app"]) return false;
        delegate = [SBNotifications new];
        UNUserNotificationCenter.currentNotificationCenter.delegate = delegate;
        return true;
    }
    return false;
}

// The following calls run only on worker threads. Never block the UI or the
// notification center's callback queue waiting for a permission dialog.
API_AVAILABLE(macos(10.14))
int sb_notification_permission(bool request) {
    @autoreleasepool {
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block int result = -1;
        if (request) {
            [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                                  completionHandler:^(BOOL granted, NSError *error) {
                if (error) NSLog(@"Notification authorization failed: %@", error);
                else result = granted ? 1 : 0;
                dispatch_semaphore_signal(done);
            }];
        } else {
            [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
                result = settings.authorizationStatus == UNAuthorizationStatusAuthorized ? 1 : 0;
                dispatch_semaphore_signal(done);
            }];
        }
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, (request ? 120 : 10) * NSEC_PER_SEC))) return -1;
        return result;
    }
}

API_AVAILABLE(macos(10.14))
bool sb_send_notification(const char *title, const char *body) {
    @autoreleasepool {
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = [NSString stringWithUTF8String:title];
        content.body = [NSString stringWithUTF8String:body];
        UNNotificationRequest *request = [UNNotificationRequest
            requestWithIdentifier:NSUUID.UUID.UUIDString content:content trigger:nil];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block bool accepted = false;
        [UNUserNotificationCenter.currentNotificationCenter addNotificationRequest:request
            withCompletionHandler:^(NSError *error) {
                if (error) NSLog(@"Notification delivery failed: %@", error);
                accepted = error == nil;
                dispatch_semaphore_signal(done);
            }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC))) return false;
        return accepted;
    }
}
