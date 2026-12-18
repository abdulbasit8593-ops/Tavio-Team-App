// The icons of the project page and the Projects page: Google's Material Symbols (the rounded set, as on
// fonts.google.com/icons), one name each. `raw` holds the drawings for `<Sym svg={raw.lock} size={14} />` (ui/Sym.tsx);
// the named icons are the same drawings as components, for the design system's parts that take an icon component
// (`<Icon icon={DownloadIcon} />`, a menu item's `icon`, a text field's `startIcon`): the design system then gives
// them its own sizes and colours. Only the icons listed here end up in the app.
import type { SVGProps } from 'react';
import type { IconType } from '@astryxdesign/core/Icon';
import add from '@material-symbols/svg-400/rounded/add.svg?raw';
import alternateEmail from '@material-symbols/svg-400/rounded/alternate_email.svg?raw';
import animatedImages from '@material-symbols/svg-400/rounded/animated_images.svg?raw';
import archive from '@material-symbols/svg-400/rounded/archive.svg?raw';
import arrowBack from '@material-symbols/svg-400/rounded/arrow_back.svg?raw';
import bookmarkAdd from '@material-symbols/svg-400/rounded/bookmark_add.svg?raw';
import bookmarkRemove from '@material-symbols/svg-400/rounded/bookmark_remove.svg?raw';
import check from '@material-symbols/svg-400/rounded/check.svg?raw';
import chevronRight from '@material-symbols/svg-400/rounded/chevron_right.svg?raw';
import close from '@material-symbols/svg-400/rounded/close.svg?raw';
import cloud from '@material-symbols/svg-400/rounded/cloud.svg?raw';
import cloudUpload from '@material-symbols/svg-400/rounded/cloud_upload.svg?raw';
import contentCopy from '@material-symbols/svg-400/rounded/content_copy.svg?raw';
import contentCut from '@material-symbols/svg-400/rounded/content_cut.svg?raw';
import del from '@material-symbols/svg-400/rounded/delete.svg?raw';
import description from '@material-symbols/svg-400/rounded/description.svg?raw';
import download from '@material-symbols/svg-400/rounded/download.svg?raw';
import edit from '@material-symbols/svg-400/rounded/edit.svg?raw';
import filterList from '@material-symbols/svg-400/rounded/filter_list.svg?raw';
import folder from '@material-symbols/svg-400/rounded/folder.svg?raw';
import folderOpen from '@material-symbols/svg-400/rounded/folder_open.svg?raw';
import gridView from '@material-symbols/svg-400/rounded/grid_view.svg?raw';
import highQuality from '@material-symbols/svg-400/rounded/high_quality.svg?raw';
import group from '@material-symbols/svg-400/rounded/group.svg?raw';
import image from '@material-symbols/svg-400/rounded/image.svg?raw';
import info from '@material-symbols/svg-400/rounded/info.svg?raw';
import laptop from '@material-symbols/svg-400/rounded/laptop_windows.svg?raw';
import lockFill from '@material-symbols/svg-400/rounded/lock-fill.svg?raw';
import lockOpen from '@material-symbols/svg-400/rounded/lock_open.svg?raw';
import movie from '@material-symbols/svg-400/rounded/movie.svg?raw';
import musicNote from '@material-symbols/svg-400/rounded/music_note.svg?raw';
import openInFull from '@material-symbols/svg-400/rounded/open_in_full.svg?raw';
import openInNew from '@material-symbols/svg-400/rounded/open_in_new.svg?raw';
import pauseFill from '@material-symbols/svg-400/rounded/pause-fill.svg?raw';
import personAdd from '@material-symbols/svg-400/rounded/person_add.svg?raw';
import playFill from '@material-symbols/svg-400/rounded/play_arrow-fill.svg?raw';
import replay from '@material-symbols/svg-400/rounded/replay.svg?raw';
import restartAlt from '@material-symbols/svg-400/rounded/restart_alt.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import tabNew from '@material-symbols/svg-400/rounded/tab_new_right.svg?raw';
import tune from '@material-symbols/svg-400/rounded/tune.svg?raw';
import unarchive from '@material-symbols/svg-400/rounded/unarchive.svg?raw';
import undo from '@material-symbols/svg-400/rounded/undo.svg?raw';
import viewList from '@material-symbols/svg-400/rounded/view_list.svg?raw';
import visibility from '@material-symbols/svg-400/rounded/visibility.svg?raw';
import volumeOff from '@material-symbols/svg-400/rounded/volume_off.svg?raw';
import volumeUp from '@material-symbols/svg-400/rounded/volume_up.svg?raw';
import wandStars from '@material-symbols/svg-400/rounded/wand_stars.svg?raw';
import warning from '@material-symbols/svg-400/rounded/warning.svg?raw';
import '../../ui/sym.css';

/** The drawings themselves, for `Sym`. */
export const raw = {
  add, alternateEmail, animatedImages, arrowBack, bookmarkAdd, bookmarkRemove, check, chevronRight, close, cloud, cloudUpload, contentCopy, contentCut,
  delete: del, description, download, edit, filterList, folder, folderOpen, gridView, group, image, info, laptop, lockFill, lockOpen, movie, musicNote,
  openInFull, openInNew, pauseFill, personAdd, playFill, replay, search, tabNew, tune, undo, viewList, visibility, volumeOff, volumeUp, wandStars, warning,
} as const;

/**
 * A drawing as an icon component. The design system hands it the class and style that size and colour an icon; the
 * drawing fills that box and takes the colour of the text.
 */
function symIcon(svg: string): IconType {
  function SymIcon({ className, style }: SVGProps<SVGSVGElement>) {
    return <span className={className ? `sym ${className}` : 'sym'} style={style} aria-hidden="true" dangerouslySetInnerHTML={{ __html: svg }} />;
  }
  return SymIcon as IconType;
}

export const AddIcon = symIcon(add);
export const MentionIcon = symIcon(alternateEmail);
export const FramesIcon = symIcon(animatedImages);
export const ArchiveIcon = symIcon(archive);
export const UnarchiveIcon = symIcon(unarchive);
export const BackIcon = symIcon(arrowBack);
export const LibraryAddIcon = symIcon(bookmarkAdd);
export const LibraryRemoveIcon = symIcon(bookmarkRemove);
export const CloseIcon = symIcon(close);
export const SendToDriveIcon = symIcon(cloudUpload);
export const CopyIcon = symIcon(contentCopy);
export const CutIcon = symIcon(contentCut);
export const DeleteIcon = symIcon(del);
export const DownloadIcon = symIcon(download);
export const EditIcon = symIcon(edit);
export const FilterIcon = symIcon(filterList);
export const FolderIcon = symIcon(folder);
export const FolderOpenIcon = symIcon(folderOpen);
export const GridIcon = symIcon(gridView);
/** "Get in 4K": a finished item of Google Flow in a bigger size. */
export const GetBiggerIcon = symIcon(highQuality);
export const PeopleIcon = symIcon(group);
export const PictureIcon = symIcon(image);
export const DetailsIcon = symIcon(info);
export const VideoIcon = symIcon(movie);
export const SoundIcon = symIcon(musicNote);
export const LargeIcon = symIcon(openInFull);
export const OpenOutsideIcon = symIcon(openInNew);
export const ShareIcon = symIcon(personAdd);
export const AgainIcon = symIcon(replay);
/** "Try again": a failed take is sent again as it was. */
export const RetryIcon = symIcon(restartAlt);
export const SearchIcon = symIcon(search);
export const NewTabIcon = symIcon(tabNew);
export const TuneIcon = symIcon(tune);
export const PutBackIcon = symIcon(undo);
export const ListIcon = symIcon(viewList);
export const ViewIcon = symIcon(visibility);
export const PromptIcon = symIcon(wandStars);
