#import <AppKit/AppKit.h>
#import <MediaPlayer/MediaPlayer.h>

typedef void (*Send)(const void *, uint8_t, double);
typedef void (*Release)(void *);

// These indexes are also the wire codes in macos.rs.
enum { Play, Pause, Toggle, Previous, Next, Backward, Forward, Seek };

@interface MDMediaControls : NSObject {
@public
    void *context;
    Send send;
    Release releaseContext;
    NSArray<MPRemoteCommand *> *commands;
    NSMutableArray *targets;
    NSMutableDictionary *info;
    BOOL active;
}
@end

@implementation MDMediaControls
- (void)dealloc {
    releaseContext(context);
}
@end

void *md_controls_create(void *context, Send send, Release releaseContext) {
    if (![NSThread isMainThread]) return NULL;
    MDMediaControls *session = [MDMediaControls new];
    session->context = context;
    session->send = send;
    session->releaseContext = releaseContext;
    MPRemoteCommandCenter *center = MPRemoteCommandCenter.sharedCommandCenter;
    session->commands = @[center.playCommand, center.pauseCommand, center.togglePlayPauseCommand,
                          center.previousTrackCommand, center.nextTrackCommand,
                          center.skipBackwardCommand, center.skipForwardCommand,
                          center.changePlaybackPositionCommand];
    center.skipBackwardCommand.preferredIntervals = @[@5];
    center.skipForwardCommand.preferredIntervals = @[@5];
    session->targets = [NSMutableArray array];
    __weak MDMediaControls *weakSession = session;
    for (NSUInteger i = 0; i < session->commands.count; ++i) {
        MPRemoteCommand *command = session->commands[i];
        command.enabled = NO;
        id token = [command addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            // MediaPlayer may invoke this on a background queue. Hold a strong
            // reference for the entire callback, including a concurrent close.
            MDMediaControls *owner __attribute__((objc_precise_lifetime)) = weakSession;
            if (!owner) return MPRemoteCommandHandlerStatusNoSuchContent;
            double position = 0;
            if (i == Seek) {
                position = ((MPChangePlaybackPositionCommandEvent *)event).positionTime;
                if (!isfinite(position) || position < 0) return MPRemoteCommandHandlerStatusCommandFailed;
            }
            owner->send(owner->context, (uint8_t)i, position);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [session->targets addObject:token];
    }
    return (__bridge_retained void *)session;
}

void md_controls_track(void *handle, const char *title, const char *artist, const char *album,
                       const uint8_t *png, size_t length) {
    MDMediaControls *session = (__bridge MDMediaControls *)handle;
    NSMutableDictionary *info = [NSMutableDictionary dictionary];
    info[MPMediaItemPropertyTitle] = @(title);
    info[MPMediaItemPropertyArtist] = @(artist);
    info[MPMediaItemPropertyAlbumTitle] = @(album);
    info[MPNowPlayingInfoPropertyMediaType] = @(MPNowPlayingInfoMediaTypeAudio);
    if (length) {
        NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:png length:length]];
        if (image) {
            info[MPMediaItemPropertyArtwork] = [[MPMediaItemArtwork alloc]
                initWithBoundsSize:image.size requestHandler:^NSImage *(CGSize size) {
                    NSImage *copy = [image copy];
                    copy.size = size;
                    return copy;
                }];
        }
    }
    session->info = info;
}

void md_controls_update(void *handle, bool playing, bool previous, bool next, bool seekable,
                        double position, double duration) {
    MDMediaControls *session = (__bridge MDMediaControls *)handle;
    NSArray<MPRemoteCommand *> *commands = session->commands;
    commands[Play].enabled = commands[Pause].enabled = commands[Toggle].enabled = YES;
    commands[Previous].enabled = previous;
    commands[Next].enabled = next;
    commands[Seek].enabled = seekable;
    // Give track navigation priority for headset double/triple presses.
    commands[Backward].enabled = commands[Forward].enabled = seekable && !previous && !next;
    NSMutableDictionary *info = session->info;
    info[MPMediaItemPropertyPlaybackDuration] = duration > 0 ? @(duration) : nil;
    info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = @(position);
    info[MPNowPlayingInfoPropertyPlaybackRate] = playing ? @1.0 : @0.0;
    MPNowPlayingInfoCenter *center = MPNowPlayingInfoCenter.defaultCenter;
    center.nowPlayingInfo = info;
    MPNowPlayingPlaybackState state = playing ? MPNowPlayingPlaybackStatePlaying : MPNowPlayingPlaybackStatePaused;
    if (!session->active || center.playbackState != state) center.playbackState = state;
    session->active = YES;
}

void md_controls_clear(void *handle) {
    MDMediaControls *session = (__bridge MDMediaControls *)handle;
    if (!session->active) return;
    for (MPRemoteCommand *command in session->commands) command.enabled = NO;
    MPNowPlayingInfoCenter *center = MPNowPlayingInfoCenter.defaultCenter;
    center.playbackState = MPNowPlayingPlaybackStateStopped;
    center.nowPlayingInfo = nil;
    session->info = nil;
    session->active = NO;
}

void md_controls_destroy(void *handle) {
    MDMediaControls *session = (__bridge_transfer MDMediaControls *)handle;
    md_controls_clear(handle);
    for (NSUInteger i = 0; i < session->commands.count; ++i)
        [session->commands[i] removeTarget:session->targets[i]];
}
