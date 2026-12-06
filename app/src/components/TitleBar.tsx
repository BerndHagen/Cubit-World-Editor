import { CubitMark } from './Icon';
import './TitleBar.css';

/**
 * The draggable window title bar. On Windows and Linux the native window
 * buttons are drawn over its right end; on macOS the traffic lights sit at
 * its left, so the content moves right.
 */
export function TitleBar({ platform, section }: { platform: string; section: string }) {
  return (
    <header className={`titlebar ${platform === 'darwin' ? 'mac' : ''}`}>
      <CubitMark />
      <span className="titlebar-wordmark">Cubit</span>
      <span className="titlebar-section">{section}</span>
    </header>
  );
}
