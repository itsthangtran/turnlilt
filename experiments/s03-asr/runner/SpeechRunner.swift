// Feeds recordings to one speech engine and writes every partial and final result as a JSON line.
// Every engine gets the same voice activity detector and the same end-of-segment rule, so results
// differ by engine only. In live mode audio arrives in 100 ms steps at the speed of the clock.
import AVFoundation
import Speech

let rate = 16_000
let step = rate / 10

struct Config: Decodable {
  struct Source: Decodable {
    let id: String
    let file: String
    /// An engine's own language tag, or "auto".
    let language: String
    /// Apple only: "speech" or "dictation".
    let module: String?
  }
  /// "apple", "stream" or "window".
  let kind: String
  let model: String?
  let vad: String
  let live: Bool
  /// Names and terms that the engine should expect. Only window models take them.
  let vocabulary: [String]?
  /// Sources in one job run at the same time.
  let jobs: [[Source]]
}

struct Record: Encodable {
  var type = "result"
  let source: String
  let start: Double
  let end: Double
  let final: Bool
  let text: String
  /// Seconds since the source started. Only live mode gives it a meaning.
  let at: Double
}

/// An engine that gives up on a source is a result, not a reason to stop the comparison.
struct SourceFailure: Encodable {
  var type = "failure"
  let source: String
  let error: String
  let at: Double
}

struct SourceSummary: Encodable {
  var type = "source"
  let source: String
  let seconds: Double
  /// The furthest that finished work was behind the audio that had arrived.
  let maxLag: Double
  /// From Stop, which is the end of the audio, to the last final result.
  let drain: Double
}

struct ProcessSummary: Encodable {
  var type = "process"
  let loadSeconds: Double
  let wallSeconds: Double
  let cpuSeconds: Double
  let peakFootprintBytes: UInt64
  let peakResidentBytes: Int
}

struct Failure: Error, CustomStringConvertible {
  let description: String
}

func check(_ status: transcribe_status, _ what: String) throws {
  guard status == TRANSCRIBE_OK else {
    throw Failure(description: "\(what): \(String(cString: transcribe_status_string(Int32(status.rawValue))))")
  }
}

final class Output: @unchecked Sendable {
  private let lock = NSLock()
  private let handle: FileHandle
  private let encoder = JSONEncoder()

  init(path: String) throws {
    guard FileManager.default.createFile(atPath: path, contents: nil), let handle = FileHandle(forWritingAtPath: path) else {
      throw Failure(description: "cannot write the output file")
    }
    self.handle = handle
  }

  func write(_ value: some Encodable) throws {
    let line = try encoder.encode(value) + Data("\n".utf8)
    try lock.withLock { try handle.write(contentsOf: line) }
  }
}

func readAudio(_ path: String) throws -> [Float] {
  let file = try AVAudioFile(forReading: URL(fileURLWithPath: path), commonFormat: .pcmFormatFloat32, interleaved: false)
  guard file.processingFormat.sampleRate == Double(rate), file.processingFormat.channelCount == 1,
    let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length))
  else { throw Failure(description: "recordings must be 16 kHz mono") }
  try file.read(into: buffer)
  return Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
}

// MARK: - Segments

/// Finds where speech starts and ends. One instance and one small model per source.
final class Segmenter {
  enum Event {
    case start(Int)
    case end(Int)
  }

  static let frame = 512
  private static let speech: Float = 0.5
  private static let quiet: Float = 0.35
  private static let framesToStart = 3 // 96 ms
  private static let framesToEnd = 19 // 608 ms
  private static let preroll = rate * 3 / 10
  private static let longest = rate * 20

  private let model: OpaquePointer
  private let session: OpaquePointer
  private var loudFrames = 0
  private var quietFrames = 0
  private var began: Int?
  private var lastEnd = 0

  init(path: String) throws {
    var model: OpaquePointer?
    try check(transcribe_model_load_file(path, nil, &model), "voice detector")
    var session: OpaquePointer?
    try check(transcribe_vad_session_init(model, nil, &session), "voice detector session")
    self.model = model!
    self.session = session!
  }

  deinit {
    transcribe_vad_session_free(session)
    transcribe_model_free(model)
  }

  /// `end` is the position after this frame.
  func feed(_ frame: UnsafePointer<Float>, end: Int) throws -> Event? {
    try check(transcribe_vad_stream_feed(session, frame, Int32(Self.frame)), "voice detector feed")
    var result = transcribe_vad_result()
    transcribe_vad_result_init(&result)
    try check(transcribe_vad_get_result(session, &result), "voice detector result")
    guard result.n_probs == 1, let probability = transcribe_vad_probs(session)?.pointee else {
      throw Failure(description: "the voice detector did not answer for each frame")
    }
    guard let start = began else {
      loudFrames = probability >= Self.speech ? loudFrames + 1 : 0
      guard loudFrames == Self.framesToStart else { return nil }
      let start = max(lastEnd, end - Self.framesToStart * Self.frame - Self.preroll)
      began = start
      quietFrames = 0
      return .start(start)
    }
    quietFrames = probability < Self.quiet ? quietFrames + 1 : 0
    guard quietFrames >= Self.framesToEnd || end - start >= Self.longest else { return nil }
    began = nil
    loudFrames = 0
    lastEnd = end
    return .end(end)
  }
}

// MARK: - Engines

/// One source's connection to an engine. All calls come from that source's own task.
protocol Recognizer: AnyObject {
  func begin(at start: Int) async throws
  /// New audio inside a segment, or outside one if the engine wants all of it.
  func feed(_ audio: ArraySlice<Float>, inSegment: Bool) async throws
  /// Called when no more audio is waiting, which is the moment to spend time on a partial.
  func idle() async throws
  func end(at end: Int) async throws
  /// Stop: returns after the last final result.
  func finish() async throws
}

typealias Emit = @Sendable (_ start: Double, _ end: Double, _ final: Bool, _ text: String) throws -> Void

func seconds(_ sample: Int) -> Double { Double(sample) / Double(rate) }

/// A model of the open runtime, which computes for one session at a time.
final class OpenModel: @unchecked Sendable {
  let model: OpaquePointer
  let lock = NSLock()

  init(path: String) throws {
    var model: OpaquePointer?
    try check(transcribe_model_load_file(path, nil, &model), "model")
    self.model = model!
  }

  deinit { transcribe_model_free(model) }
}

/// Runs the whole segment again for each partial and once for the final. For models without streaming.
final class WindowRecognizer: Recognizer {
  private static let partialEvery = rate

  private let model: OpenModel
  private let session: OpaquePointer
  private let language: String
  private let partials: Bool
  private let vocabulary: [UnsafePointer<CChar>?]
  private let emit: Emit
  private var start = 0
  private var audio: [Float] = []
  private var decoded = 0

  init(model: OpenModel, language: String, partials: Bool, vocabulary: [String], emit: @escaping Emit) throws {
    guard vocabulary.isEmpty || transcribe_model_supports(model.model, TRANSCRIBE_FEATURE_VOCABULARY) else {
      throw Failure(description: "this model takes no vocabulary")
    }
    var session: OpaquePointer?
    try check(transcribe_session_init(model.model, nil, &session), "session")
    self.model = model
    self.session = session!
    self.language = language
    self.partials = partials
    self.vocabulary = vocabulary.map { UnsafePointer(strdup($0)) }
    self.emit = emit
  }

  deinit {
    transcribe_session_free(session)
    vocabulary.forEach { free(UnsafeMutablePointer(mutating: $0)) }
  }

  func begin(at start: Int) {
    self.start = start
    audio.removeAll(keepingCapacity: true)
    decoded = 0
  }

  func feed(_ audio: ArraySlice<Float>, inSegment: Bool) {
    if inSegment { self.audio += audio }
  }

  func idle() throws {
    guard partials, audio.count - decoded >= Self.partialEvery else { return }
    try decode(final: false)
  }

  func end(at end: Int) throws {
    try decode(final: true)
    audio.removeAll(keepingCapacity: true)
    decoded = 0
  }

  func finish() {}

  private func decode(final: Bool) throws {
    decoded = audio.count
    var params = transcribe_run_params()
    transcribe_run_params_init(&params)
    let text = try model.lock.withLock {
      let status = vocabulary.withUnsafeBufferPointer { terms in
        params.vocabulary = terms.isEmpty ? nil : terms.baseAddress
        params.n_vocabulary = Int32(terms.count)
        guard language != "auto" else { return transcribe_run(session, audio, Int32(audio.count), &params) }
        return language.withCString { tag in
          params.language = tag
          return transcribe_run(session, audio, Int32(audio.count), &params)
        }
      }
      if status == TRANSCRIBE_ERR_INPUT_TOO_SHORT { return "" }
      try check(status, "recognition")
      return String(cString: transcribe_full_text(session))
    }
    try emit(seconds(start), seconds(start + audio.count), final, text)
  }
}

/// Keeps the model's state between steps. A model computes for one stream at a time, so each source
/// loads its own. The file is mapped, so the weights are in memory once.
final class StreamRecognizer: Recognizer {
  private let model: OpenModel
  private let session: OpaquePointer
  private let language: String
  private let emit: Emit
  private var start = 0
  private var count = 0

  init(model: OpenModel, language: String, emit: @escaping Emit) throws {
    var session: OpaquePointer?
    try check(transcribe_session_init(model.model, nil, &session), "session")
    self.model = model
    self.session = session!
    self.language = language
    self.emit = emit
  }

  deinit { transcribe_session_free(session) }

  func begin(at start: Int) throws {
    self.start = start
    count = 0
    var params = transcribe_run_params()
    transcribe_run_params_init(&params)
    try language.withCString { tag in
      params.language = tag
      try check(transcribe_stream_begin(session, &params, nil), "stream start")
    }
  }

  func feed(_ audio: ArraySlice<Float>, inSegment: Bool) throws {
    guard inSegment else { return }
    count += audio.count
    var update = transcribe_stream_update()
    transcribe_stream_update_init(&update)
    try check(audio.withUnsafeBufferPointer { transcribe_stream_feed(session, $0.baseAddress, Int32($0.count), &update) }, "stream feed")
    if update.result_changed { try emitText(final: false) }
  }

  func idle() {}

  func end(at end: Int) throws {
    var update = transcribe_stream_update()
    transcribe_stream_update_init(&update)
    try check(transcribe_stream_finalize(session, &update), "stream end")
    try emitText(final: true)
    transcribe_stream_reset(session)
  }

  func finish() {}

  private func emitText(final: Bool) throws {
    try emit(seconds(start), seconds(start + count), final, String(cString: transcribe_full_text(session)))
  }
}

/// Apple's on-device analyzer. It gets all audio and a request to finalize at the end of each segment.
@available(macOS 26, *)
final class AppleRecognizer: Recognizer {
  private let analyzer: SpeechAnalyzer
  private let format: AVAudioFormat
  private let input: AsyncStream<AnalyzerInput>.Continuation
  private let results: Task<Void, Error>
  private var finalizing: [Task<Void, Error>] = []

  static func module(_ name: String?, locale: String) -> any SpeechModule {
    let locale = Locale(identifier: locale)
    return name == "speech"
      ? SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [.audioTimeRange])
      : DictationTranscriber(locale: locale, contentHints: [], transcriptionOptions: [.punctuation], reportingOptions: [.volatileResults], attributeOptions: [.audioTimeRange])
  }

  init(module: any SpeechModule, emit: @escaping Emit) async throws {
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]),
      format.sampleRate == Double(rate), format.commonFormat == .pcmFormatInt16, format.channelCount == 1
    else { throw Failure(description: "the analyzer does not take 16 kHz 16-bit mono audio") }
    self.format = format
    analyzer = SpeechAnalyzer(modules: [module], options: .init(priority: .userInitiated, modelRetention: .processLifetime))
    let (stream, input) = AsyncStream.makeStream(of: AnalyzerInput.self)
    self.input = input
    results = Task {
      func forward(_ range: CMTimeRange, _ final: Bool, _ text: AttributedString) throws {
        try emit(range.start.seconds, range.end.seconds, final, String(text.characters))
      }
      if let speech = module as? SpeechTranscriber {
        for try await result in speech.results { try forward(result.range, result.isFinal, result.text) }
      } else if let dictation = module as? DictationTranscriber {
        for try await result in dictation.results { try forward(result.range, result.isFinal, result.text) }
      }
    }
    try await analyzer.prepareToAnalyze(in: format)
    try await analyzer.start(inputSequence: stream)
  }

  func begin(at start: Int) {}

  func feed(_ audio: ArraySlice<Float>, inSegment: Bool) throws {
    guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(audio.count)) else {
      throw Failure(description: "no audio buffer")
    }
    buffer.frameLength = AVAudioFrameCount(audio.count)
    for (i, value) in audio.enumerated() {
      buffer.int16ChannelData![0][i] = Int16(max(-32768, min(32767, (value * 32767).rounded())))
    }
    input.yield(AnalyzerInput(buffer: buffer))
  }

  func idle() {}

  func end(at end: Int) {
    let time = CMTime(value: CMTimeValue(end), timescale: CMTimeScale(rate))
    finalizing.append(Task { [analyzer] in try await analyzer.finalize(through: time) })
  }

  func finish() async throws {
    input.finish()
    // First, because a request to finalize through the very end of the input never returns on its own.
    try await analyzer.finalizeAndFinishThroughEndOfInput()
    // Failures also end the results, so nothing is lost here.
    for task in finalizing { _ = await task.result }
    try await results.value
  }
}

// MARK: - Runs

func run(_ audio: [Float], source: String, live: Bool, segmenter: Segmenter, recognizer: any Recognizer, clock start: ContinuousClock.Instant,
  output: Output) async throws {
  let clock = ContinuousClock()
  func now() -> Double { (clock.now - start) / .seconds(1) }
  let whole = seconds(audio.count)
  var done = 0
  var inSegment = false
  var maxLag = 0.0
  while done < audio.count {
    var arrived = audio.count
    if live {
      arrived = min(audio.count, Int(now() * 10) * step)
      if arrived == done {
        try await clock.sleep(until: start + .seconds(seconds(done + step)))
        continue
      }
    }
    while done < arrived {
      // Frames cross the 100 ms steps, so the rest of a step waits for the next one.
      let end = done + Segmenter.frame
      guard end <= arrived else { break }
      let event = try audio.withUnsafeBufferPointer { try segmenter.feed($0.baseAddress! + done, end: end) }
      switch event {
      case .start(let from):
        inSegment = true
        try await recognizer.begin(at: from)
        // An engine that takes all audio already has the part before this frame.
        if !(recognizer is AlwaysFed) { try await recognizer.feed(audio[from..<done], inSegment: true) }
        try await recognizer.feed(audio[done..<end], inSegment: true)
      case .end(let at):
        try await recognizer.feed(audio[done..<end], inSegment: true)
        try await recognizer.end(at: at)
        inSegment = false
      case nil:
        try await recognizer.feed(audio[done..<end], inSegment: inSegment)
      }
      done = end
    }
    if arrived == audio.count {
      if done < arrived { try await recognizer.feed(audio[done..<arrived], inSegment: inSegment) }
      done = arrived
    } else {
      if inSegment { try await recognizer.idle() }
      maxLag = max(maxLag, now() - seconds(done))
      if arrived - done < Segmenter.frame { try await clock.sleep(until: start + .seconds(seconds(arrived + step))) }
    }
  }
  if inSegment { try await recognizer.end(at: audio.count) }
  try await recognizer.finish()
  try output.write(SourceSummary(source: source, seconds: whole, maxLag: maxLag, drain: now() - whole))
}

/// Marks an engine that also takes the audio between segments.
protocol AlwaysFed {}
@available(macOS 26, *)
extension AppleRecognizer: AlwaysFed {}

func processSummary(load: Double, wall: Double) -> ProcessSummary {
  var usage = rusage()
  getrusage(RUSAGE_SELF, &usage)
  func time(_ t: timeval) -> Double { Double(t.tv_sec) + Double(t.tv_usec) / 1e6 }
  var info = rusage_info_v4()
  _ = withUnsafeMutablePointer(to: &info) { pointer in
    pointer.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, $0) }
  }
  return ProcessSummary(loadSeconds: load, wallSeconds: wall, cpuSeconds: time(usage.ru_utime) + time(usage.ru_stime),
    peakFootprintBytes: info.ri_lifetime_max_phys_footprint, peakResidentBytes: usage.ru_maxrss)
}

@main struct SpeechRunner {
  static func main() async {
    do {
      let arguments = CommandLine.arguments
      switch arguments.count > 1 ? arguments[1] : "" {
      case "run" where arguments.count == 4:
        try await runJobs(JSONDecoder().decode(Config.self, from: Data(contentsOf: URL(fileURLWithPath: arguments[2]))), to: Output(path: arguments[3]))
      case "install" where arguments.count > 2: try await install(Array(arguments[2...]))
      case "release": try await release()
      default: throw Failure(description: "usage: SpeechRunner run <config.json> <results.jsonl> | install <module:locale>... | release")
      }
    } catch {
      FileHandle.standardError.write(Data("error: \(error)\n".utf8))
      exit(1)
    }
  }

  static func runJobs(_ config: Config, to output: Output) async throws {
    transcribe_log_set({ _, _, _ in }, nil)
    let clock = ContinuousClock()
    let begun = clock.now
    // A streaming model serves one source, a window model serves all.
    let sources = config.jobs.map(\.count).max() ?? 0
    let models = try (0..<(config.kind == "apple" ? 0 : config.kind == "stream" ? sources : 1)).map { _ in try OpenModel(path: config.model!) }
    let loaded = clock.now
    for (number, job) in config.jobs.enumerated() {
      let ready = try await withThrowingTaskGroup(of: (Int, [Float], Segmenter, any Recognizer, StartTime).self) { group in
        for (index, source) in job.enumerated() {
          group.addTask {
            let time = StartTime()
            let emit: Emit = { start, end, final, text in
              try output.write(Record(source: source.id, start: start, end: end, final: final, text: text, at: time.elapsed()))
            }
            let recognizer: any Recognizer
            switch config.kind {
            case "window":
              recognizer = try WindowRecognizer(model: models[0], language: source.language, partials: config.live, vocabulary: config.vocabulary ?? [], emit: emit)
            case "stream": recognizer = try StreamRecognizer(model: models[index], language: source.language, emit: emit)
            case "apple":
              guard #available(macOS 26, *) else { throw Failure(description: "Apple's analyzer needs macOS 26") }
              recognizer = try await AppleRecognizer(module: AppleRecognizer.module(source.module, locale: source.language), emit: emit)
            default: throw Failure(description: "unknown engine kind \(config.kind)")
            }
            return (index, try readAudio(source.file), try Segmenter(path: config.vad), recognizer, time)
          }
        }
        return try await group.reduce(into: []) { $0.append($1) }
      }
      let start = clock.now
      ready.forEach { $0.4.set(start) }
      try await withThrowingTaskGroup(of: Void.self) { group in
        for (index, audio, segmenter, recognizer, _) in ready {
          nonisolated(unsafe) let segmenter = segmenter
          nonisolated(unsafe) let recognizer = recognizer
          group.addTask {
            do {
              try await run(audio, source: job[index].id, live: config.live, segmenter: segmenter, recognizer: recognizer, clock: start, output: output)
            } catch {
              try output.write(SourceFailure(source: job[index].id, error: "\(error)", at: (clock.now - start) / .seconds(1)))
            }
          }
        }
        try await group.waitForAll()
      }
      if number % 50 == 49 { print("\(number + 1) of \(config.jobs.count)") }
    }
    try output.write(processSummary(load: (loaded - begun) / .seconds(1), wall: (clock.now - loaded) / .seconds(1)))
  }

  /// Asks macOS for Apple's models. macOS shares and updates them, so no revision can be pinned.
  static func install(_ names: [String]) async throws {
    guard #available(macOS 26, *) else { throw Failure(description: "Apple's analyzer needs macOS 26") }
    for name in names {
      let parts = name.split(separator: ":").map(String.init)
      let module = AppleRecognizer.module(parts[0], locale: parts[1])
      if let request = try await AssetInventory.assetInstallationRequest(supporting: [module]) { try await request.downloadAndInstall() }
      print(name, await AssetInventory.status(forModules: [module]))
    }
  }

  static func release() async throws {
    guard #available(macOS 26, *) else { return }
    for locale in await AssetInventory.reservedLocales { print(locale.identifier, await AssetInventory.release(reservedLocale: locale)) }
  }
}

/// The start of the audio, known only after the engine is ready.
final class StartTime: @unchecked Sendable {
  private let lock = NSLock()
  private var start: ContinuousClock.Instant?

  func set(_ value: ContinuousClock.Instant) { lock.withLock { start = value } }
  func elapsed() -> Double { lock.withLock { start.map { (ContinuousClock().now - $0) / .seconds(1) } ?? 0 } }
}
