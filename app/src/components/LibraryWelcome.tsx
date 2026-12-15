import type { Library } from '../shared/api';
import { Icon, type IconName } from './Icon';
import './LibraryWelcome.css';

const CAN: [IconName, string, string][] = [
  ['look', 'Fly through a world', 'In 3D, drawn with your game’s own textures, any version from 1.13 to 26.3.'],
  ['fill', 'Select and change blocks', 'Fill, replace, smooth, stack, move, shapes and brushes, with undo.'],
  ['paste', 'Paste schematics', '.schem, .nbt, .litematic, .mcstructure and .schematic files from your library, from any version or edition.'],
  ['shield', 'Keep the world safe', 'Changes stay apart until you save, and a backup is made first.'],
];

/**
 * The library without worlds: what a world is, one place to bring one in
 * (a drop anywhere on the window, or Browse), where Cubit looked for the
 * game's saves, and once, what Cubit does.
 */
export function LibraryWelcome({ library, onAdd }: { library: Library; onAdd(): void }) {
  const savesFound = library.sources.some((s) => s.isDefault && s.available);
  return (
    <div className="welcome">
      <div className="welcome-main">
        <h2>Add your first world</h2>
        <p className="welcome-lead">
          A world is a folder with a <span className="mono">level.dat</span> file in it, such as <span className="mono">.minecraft\saves\My World</span>. Cubit shows it here and never moves it.
        </p>
        <div className="welcome-drop">
          <span className="welcome-plus">
            <Icon name="plus" size={22} />
          </span>
          <strong>Drop a world folder anywhere on this window</strong>
          <span>or</span>
          <button className="button primary" onClick={onAdd}>
            <Icon name="folder" />
            Browse for a folder
          </button>
        </div>
        <ul className="welcome-ways">
          <li>
            <Icon name="openFile" />
            <div>
              <strong>Any of these work</strong>
              <span>A world folder, a folder of worlds such as a backup, or a server’s folder. Nothing is copied or moved. Unpack a .zip first.</span>
            </div>
          </li>
          <li className={savesFound ? '' : 'warning'}>
            <Icon name={savesFound ? 'folder' : 'warning'} />
            <div>
              <strong>{savesFound ? 'Minecraft’s saves folder has no worlds yet' : 'Minecraft’s saves folder was not found'}</strong>
              <span>
                Cubit looked in <span className="mono">{library.savesFolder}</span>. If the game lives elsewhere, as with a launcher like Prism or CurseForge, add that instance’s saves folder.
              </span>
            </div>
          </li>
        </ul>
      </div>
      <aside className="welcome-side" aria-label="What Cubit does">
        <h3>What you can do here</h3>
        <ul>
          {CAN.map(([icon, title, text]) => (
            <li key={title}>
              <span className="welcome-icon">
                <Icon name={icon} />
              </span>
              <div>
                <strong>{title}</strong>
                <span>{text}</span>
              </div>
            </li>
          ))}
        </ul>
        <h3>Opening a world</h3>
        <p>Close the world in Minecraft first. While the game has it open, Cubit shows it and checks it, but does not change it.</p>
      </aside>
    </div>
  );
}
