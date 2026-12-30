// Local-only speech adapter prototype. No microphone, file, or networking code.
// The app passes an intentionally captured command buffer; user authorization
// must be initiated separately. A successful transcript never executes edits.
#import <Foundation/Foundation.h>
#import <Speech/Speech.h>
#import <AVFoundation/AVFoundation.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

enum { SS_OK=0, SS_NO_OFFLINE=1, SS_NOT_AUTHORIZED=2, SS_BAD_INPUT=3,
       SS_FAILED=4, SS_TIMEOUT=5, SS_EMPTY=6, SS_CANCELLED=7 };
static SFSpeechRecognizer *local_recognizer(const char *locale) {
    NSString *identifier = locale ? [NSString stringWithUTF8String:locale] : nil;
    SFSpeechRecognizer *r = identifier.length
        ? [[SFSpeechRecognizer alloc] initWithLocale:[[NSLocale alloc] initWithLocaleIdentifier:identifier]]
        : [[SFSpeechRecognizer alloc] init];
    if (!r || !r.supportsOnDeviceRecognition || !r.isAvailable) return nil;
    return r;
}
int ss_local_speech_status(const char *locale) {
    @autoreleasepool {
        if (!local_recognizer(locale)) return SS_NO_OFFLINE;
        return [SFSpeechRecognizer authorizationStatus] == SFSpeechRecognizerAuthorizationStatusAuthorized
            ? SS_OK : SS_NOT_AUTHORIZED;
    }
}
// Only call from an intentional UI permission action and a worker thread;
// never request authorization as a side effect of probing capabilities.
int ss_local_speech_authorize(const char *locale) {
    @autoreleasepool {
        if (!local_recognizer(locale)) return SS_NO_OFFLINE;
        SFSpeechRecognizerAuthorizationStatus status = [SFSpeechRecognizer authorizationStatus];
        if (status != SFSpeechRecognizerAuthorizationStatusNotDetermined)
            return status == SFSpeechRecognizerAuthorizationStatusAuthorized ? SS_OK : SS_NOT_AUTHORIZED;
        if ([NSThread isMainThread]) return SS_BAD_INPUT;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block SFSpeechRecognizerAuthorizationStatus outcome = SFSpeechRecognizerAuthorizationStatusNotDetermined;
        [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus s) {
            outcome = s;
            dispatch_semaphore_signal(done);
        }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)))
            return SS_TIMEOUT;
        return outcome == SFSpeechRecognizerAuthorizationStatusAuthorized ? SS_OK : SS_NOT_AUTHORIZED;
    }
}
int ss_local_speech_transcribe(const float *pcm, size_t frames, double rate,
                              const char *locale, char **transcript, int (*cancelled)(void *), void *context) {
    if (!transcript) return SS_BAD_INPUT;
    *transcript = NULL;
    if (!pcm || !isfinite(rate) || rate < 8000 || rate > 192000 ||
        frames == 0 || (double)frames > 12.0 * rate || [NSThread isMainThread])
        return SS_BAD_INPUT;
    for (size_t i=0; i<frames; ++i) if (!isfinite(pcm[i])) return SS_BAD_INPUT;
    @autoreleasepool {
        SFSpeechRecognizer *r = local_recognizer(locale);
        if (!r) return SS_NO_OFFLINE;
        if ([SFSpeechRecognizer authorizationStatus] != SFSpeechRecognizerAuthorizationStatusAuthorized)
            return SS_NOT_AUTHORIZED;
        AVAudioFormat *format = [[AVAudioFormat alloc] initStandardFormatWithSampleRate:rate channels:1];
        AVAudioPCMBuffer *buffer = [[AVAudioPCMBuffer alloc] initWithPCMFormat:format frameCapacity:(AVAudioFrameCount)frames];
        if (!buffer || !buffer.floatChannelData) return SS_BAD_INPUT;
        buffer.frameLength = (AVAudioFrameCount)frames;
        memcpy(buffer.floatChannelData[0], pcm, frames * sizeof(float));
        SFSpeechAudioBufferRecognitionRequest *req = [SFSpeechAudioBufferRecognitionRequest new];
        req.requiresOnDeviceRecognition = YES; // no server fallback
        req.shouldReportPartialResults = NO;
        req.taskHint = SFSpeechRecognitionTaskHintDictation;
        req.contextualStrings = @[@"StinStudio", @"autotune", @"ad-libs", @"de-esser", @"formant", @"2hollis", @"Digital Halo"];
        NSOperationQueue *queue = [NSOperationQueue new];
        queue.maxConcurrentOperationCount = 1;
        r.queue = queue;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        NSLock *lock = [NSLock new];
        __block BOOL completed = NO;
        __block NSString *answer = nil;
        __block int status = SS_FAILED;
        SFSpeechRecognitionTask *task = [r recognitionTaskWithRequest:req resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
            [lock lock];
            if (!completed && (error || result.isFinal)) {
                completed = YES;
                if (error) status = SS_FAILED;
                else {
                    answer = [result.bestTranscription.formattedString copy];
                    status = answer.length ? SS_OK : SS_EMPTY;
                }
                dispatch_semaphore_signal(done);
            }
            [lock unlock];
        }];
        if (!task) return SS_FAILED;
        [req appendAudioPCMBuffer:buffer];
        [req endAudio];
        long wait = 1;
        BOOL stopped = NO;
        for (int elapsed=0; elapsed<180; ++elapsed) {
            if (cancelled && cancelled(context)) { stopped=YES; break; }
            wait = dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC));
            if (!wait) break;
        }
        [lock lock];
        if (stopped || wait) { completed = YES; status = stopped ? SS_CANCELLED : SS_TIMEOUT; }
        if (status == SS_OK) {
            *transcript = strdup(answer.UTF8String);
            if (!*transcript) status = SS_FAILED;
        }
        int result = status;
        [lock unlock];
        if (stopped || wait) [task cancel];
        return result;
    }
}
void ss_local_speech_free(char *text) { free(text); }
