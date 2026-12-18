#import <Foundation/Foundation.h>
#import <AVFAudio/AVFAudio.h>

// Only use an installed, exact match. The command-line 'say' tool silently
// substitutes a basic system voice when a requested voice is missing.
static AVSpeechSynthesisVoice *premium(NSString *identifier) {
    if (@available(macOS 13.0, *)) {
        for (AVSpeechSynthesisVoice *voice in AVSpeechSynthesisVoice.speechVoices) {
            if (voice.quality == AVSpeechSynthesisVoiceQualityPremium &&
                [voice.identifier isEqualToString:identifier]) return voice;
        }
    }
    return nil;
}

int cc_voice_status(const char *identifier) {
    @autoreleasepool {
        NSString *name = @(identifier);
        if (!premium(name)) return 0;
        return [[AVSpeechSynthesisVoice voiceWithLanguage:@"en-US"].identifier isEqualToString:name] ? 2 : 1;
    }
}

// Render sequentially into one PCM file. Only the calling thread accesses
// the caller's C buffers. AVFAudio callbacks may arrive on another queue.
int cc_narrate(const char *identifier, const char *path, const char *const *texts,
               size_t count, double *ends, float speed, double timeout) {
    @autoreleasepool {
        AVSpeechSynthesisVoice *voice = premium(@(identifier));
        if (!voice) return 1;
        AVSpeechSynthesizer *synth = [AVSpeechSynthesizer new];
        NSURL *url = [NSURL fileURLWithPath:@(path)];
        double deadline = NSProcessInfo.processInfo.systemUptime + timeout;
        __block AVAudioFile *file = nil;
        for (size_t index = 0; index < count; index++) {
            AVSpeechUtterance *speech = [AVSpeechUtterance speechUtteranceWithString:@(texts[index])];
            speech.voice = voice;
            speech.rate = AVSpeechUtteranceDefaultSpeechRate * speed;
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            __block NSError *error = nil;
            [synth writeUtterance:speech toBufferCallback:^(AVAudioBuffer *buffer) {
                AVAudioPCMBuffer *pcm = (AVAudioPCMBuffer *)buffer;
                if (!pcm.frameLength) {
                    dispatch_semaphore_signal(done);
                    return;
                }
                if (error) return;
                if (!file) {
                    NSDictionary *settings = @{AVFormatIDKey: @(kAudioFormatLinearPCM),
                        AVSampleRateKey: @(pcm.format.sampleRate), AVNumberOfChannelsKey: @(pcm.format.channelCount),
                        AVLinearPCMBitDepthKey: @16, AVLinearPCMIsFloatKey: @NO, AVLinearPCMIsBigEndianKey: @NO};
                    file = [[AVAudioFile alloc] initForWriting:url settings:settings
                        commonFormat:pcm.format.commonFormat interleaved:pcm.format.interleaved error:&error];
                }
                if (file) [file writeFromBuffer:pcm error:&error];
            }];
            // The CLI runs on the main thread. Keep AVFAudio's run loop alive.
            while (dispatch_semaphore_wait(done, DISPATCH_TIME_NOW) != 0) {
                if (NSProcessInfo.processInfo.systemUptime >= deadline) {
                    [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    return 2;
                }
                [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.005]];
            }
            if (error || !file) return 3;
            ends[index] = (double)file.length / file.processingFormat.sampleRate;
        }
        if (@available(macOS 15.0, *)) [file close];
        file = nil; // Earlier versions finalize the WAV on release.
        return 0;
    }
}
