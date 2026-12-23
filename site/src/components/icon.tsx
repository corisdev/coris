// Codicons (CC BY 4.0, © Microsoft), the files the app itself draws.
import add from '../../../assets/icons/codicons/add.svg?raw';
import arrowUp from '../../../assets/icons/codicons/arrow-up.svg?raw';
import check from '../../../assets/icons/codicons/check.svg?raw';
import comment from '../../../assets/icons/codicons/comment.svg?raw';
import copy from '../../../assets/icons/codicons/copy.svg?raw';
import file from '../../../assets/icons/codicons/file.svg?raw';
import files from '../../../assets/icons/codicons/files.svg?raw';
import folder from '../../../assets/icons/codicons/folder.svg?raw';
import history from '../../../assets/icons/codicons/history.svg?raw';
import runAll from '../../../assets/icons/codicons/run-all.svg?raw';
import search from '../../../assets/icons/codicons/search.svg?raw';
import sourceControl from '../../../assets/icons/codicons/source-control.svg?raw';

const icons = {
  add,
  'arrow-up': arrowUp,
  check,
  comment,
  copy,
  file,
  files,
  folder,
  history,
  'run-all': runAll,
  search,
  'source-control': sourceControl,
};

export type IconName = keyof typeof icons;

export function Icon({ name }: { name: IconName }) {
  return <span className="icon" aria-hidden dangerouslySetInnerHTML={{ __html: icons[name] }} />;
}
