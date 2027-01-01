// Whether macOS is in Dark, which the journeys and their pictures need.
import { EnvironmentProblem, capture } from './processes.mjs';

/** "Dark", or null. macOS has no value in Light, so that looks the same as an answer that cannot be read. */
const answer = () => capture('/usr/bin/defaults', ['read', '-g', 'AppleInterfaceStyle']);

/** Only a clear "Dark" will do. */
export function checkDark(style = answer()) {
  if (style?.trim() !== 'Dark') throw new EnvironmentProblem('macOS must be in Dark');
  return 'macOS is in Dark';
}
