#import <Foundation/Foundation.h>

// One streamed HTTP request. Keep the prototypes in sync with net.rs.
enum { PBNetStatus = 0, PBNetData = 1, PBNetDone = 2, PBNetFailed = 3 };
typedef void (*PBNetEvent)(void *context, int32_t kind, int32_t code, const uint8_t *bytes, size_t length);
typedef void (*PBNetRelease)(void *context);

@interface PBNetRequest : NSObject <NSURLSessionDataDelegate>
@property(nonatomic) void *context;
@property(nonatomic) PBNetEvent event;
@property(nonatomic) PBNetRelease release_context;
@end

@implementation PBNetRequest
- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response
     completionHandler:(void (^)(NSURLSessionResponseDisposition))completion {
    (void)session; (void)task;
    NSInteger status = [response isKindOfClass:NSHTTPURLResponse.class]
        ? ((NSHTTPURLResponse *)response).statusCode : 0;
    _event(_context, PBNetStatus, (int32_t)status, NULL, 0);
    completion(NSURLSessionResponseAllow);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    (void)session; (void)task;
    [data enumerateByteRangesUsingBlock:^(const void *bytes, NSRange range, BOOL *stop) {
        (void)stop;
        self->_event(self->_context, PBNetData, 0, bytes, range.length);
    }];
}

// A redirect could carry the key and the text to another host: report it, never follow it.
- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
             completionHandler:(void (^)(NSURLRequest *))completion {
    (void)session; (void)task; (void)response; (void)request;
    completion(nil);
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    (void)task;
    if (error) {
        NSData *text = [error.localizedDescription dataUsingEncoding:NSUTF8StringEncoding];
        _event(_context, PBNetFailed, (int32_t)error.code, text.bytes, text.length);
    } else {
        _event(_context, PBNetDone, 0, NULL, 0);
    }
    [session finishTasksAndInvalidate];
}

// The last message a session sends its delegate, so nothing can use the context after it.
- (void)URLSession:(NSURLSession *)session didBecomeInvalidWithError:(NSError *)error {
    (void)session; (void)error;
    if (_context) _release_context(_context);
    _context = NULL;
}
@end

// `headers` holds name, value, name, value… Returns a retained task, or NULL without ever
// touching the context.
void *pb_net_start(const char *method, const char *url, const char *const *headers, size_t count,
                   const uint8_t *body, size_t length, double idle, double total, uint32_t direct,
                   PBNetEvent event, PBNetRelease release_context, void *context) {
    @autoreleasepool {
        NSURL *address = [NSURL URLWithString:@(url)];
        if (!address.host.length) return NULL;
        // Ephemeral: no cache, cookies or stored credentials.
        NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
        config.HTTPCookieStorage = nil;
        config.URLCredentialStorage = nil;
        config.URLCache = nil;
        config.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
        config.timeoutIntervalForRequest = idle;
        config.timeoutIntervalForResource = total;
        // A server on this Mac or network is not reached through the system proxy.
        if (direct) config.connectionProxyDictionary = @{};

        NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:address];
        request.HTTPMethod = @(method);
        request.timeoutInterval = idle;
        for (size_t i = 0; i + 1 < count; i += 2) {
            NSString *name = [NSString stringWithUTF8String:headers[i]];
            NSString *value = [NSString stringWithUTF8String:headers[i + 1]];
            if (name && value) [request setValue:value forHTTPHeaderField:name];
        }
        if (length) request.HTTPBody = [NSData dataWithBytes:body length:length];

        PBNetRequest *delegate = [PBNetRequest new];
        delegate.event = event;
        delegate.release_context = release_context;
        delegate.context = context;
        NSURLSession *session = [NSURLSession sessionWithConfiguration:config delegate:delegate delegateQueue:nil];
        NSURLSessionDataTask *task = [session dataTaskWithRequest:request];
        [task resume];
        return (__bridge_retained void *)task;
    }
}

void pb_net_cancel(void *handle) {
    if (handle) [(__bridge NSURLSessionTask *)handle cancel];
}

void pb_net_release(void *handle) {
    if (handle) CFRelease(handle);
}
