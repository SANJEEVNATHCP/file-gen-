use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use quick_xml::{
    events::{BytesStart, Event},
    Reader, Writer,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::error::AppError;

use super::{
    processing_error, MAX_OFFICE_OUTPUT_BYTES, MAX_OFFICE_PACKAGE_BYTES, MAX_OFFICE_PACKAGE_ENTRIES,
};

type Package = BTreeMap<String, Vec<u8>>;
type XmlAttributes = Vec<(String, String)>;
type ParsedXmlElement = (String, XmlAttributes);

const PRESENTATION_XML: &str = "ppt/presentation.xml";
const PRESENTATION_RELS: &str = "ppt/_rels/presentation.xml.rels";
const CONTENT_TYPES_XML: &str = "[Content_Types].xml";

#[derive(Debug, Clone)]
struct Relationship {
    id: String,
    kind: String,
    target: String,
    target_mode: Option<String>,
}

#[derive(Debug)]
struct XmlElement {
    name: String,
    attributes: XmlAttributes,
}

#[derive(Default)]
struct ContentTypes {
    defaults: HashMap<String, String>,
    overrides: HashMap<String, String>,
    additions: Vec<XmlElement>,
}

struct PresentationMerge<'a> {
    task_id: &'a str,
    package: Package,
    content_types: ContentTypes,
    used_relationship_ids: HashSet<String>,
    next_relationship_id: u64,
    next_slide_id: u64,
    next_master_id: u64,
    expected_slide_count: usize,
}

pub(crate) fn merge_presentations(
    task_id: &str,
    paths: &[impl AsRef<Path>],
    output_path: &Path,
) -> Result<(), AppError> {
    if paths.len() < 2 {
        return Err(processing_error(
            task_id,
            "PPTX merging requires at least two presentations",
        ));
    }

    let mut total_expanded_bytes = 0u64;
    for path in paths {
        total_expanded_bytes = total_expanded_bytes
            .checked_add(package_expanded_size(task_id, path.as_ref())?)
            .filter(|size| *size <= MAX_OFFICE_PACKAGE_BYTES)
            .ok_or_else(|| {
                processing_error(
                    task_id,
                    "combined source presentations exceed the 256 MiB expanded-size limit",
                )
            })?;
    }

    let package = read_package(task_id, paths[0].as_ref())?;
    let base_presentation = required_entry(task_id, &package, PRESENTATION_XML)?;
    let base_relationships = parse_relationships(
        task_id,
        required_entry(task_id, &package, PRESENTATION_RELS)?,
    )?;
    let base_slide_ids = list_entries(task_id, base_presentation, "sldIdLst", "sldId")?;
    if base_slide_ids.is_empty() {
        return Err(processing_error(
            task_id,
            "the first PPTX presentation contains no slides",
        ));
    }
    let base_slide_size = slide_size(task_id, base_presentation)?;
    let base_relationship_id = next_numeric_id(
        base_relationships
            .iter()
            .map(|relationship| relationship.id.as_str()),
        "rId",
        task_id,
    )?;
    let next_slide_id = next_attribute_id(&base_slide_ids, "id", 256, task_id)?;
    let base_master_ids =
        list_entries(task_id, base_presentation, "sldMasterIdLst", "sldMasterId")?;
    let next_master_id = next_attribute_id(&base_master_ids, "id", 0, task_id)?;
    let content_types_xml = required_entry(task_id, &package, CONTENT_TYPES_XML)?;
    let content_types = ContentTypes::parse(task_id, content_types_xml)?;

    let mut merge = PresentationMerge {
        task_id,
        package,
        content_types,
        used_relationship_ids: base_relationships
            .iter()
            .map(|relationship| relationship.id.clone())
            .collect(),
        next_relationship_id: base_relationship_id,
        next_slide_id,
        next_master_id,
        expected_slide_count: base_slide_ids.len(),
    };

    for (deck_index, path) in paths.iter().enumerate().skip(1) {
        let source = read_package(task_id, path.as_ref())?;
        merge.merge_deck(&source, deck_index + 1, base_slide_size)?;
    }

    let additions = std::mem::take(&mut merge.content_types.additions);
    if !additions.is_empty() {
        let xml = required_entry(task_id, &merge.package, CONTENT_TYPES_XML)?;
        merge.package.insert(
            CONTENT_TYPES_XML.to_owned(),
            append_xml_children(task_id, xml, "Types", additions)?,
        );
    }
    validate_package_graph(task_id, &merge.package, merge.expected_slide_count)?;
    write_package(task_id, output_path, &merge.package)?;
    Ok(())
}

impl PresentationMerge<'_> {
    fn merge_deck(
        &mut self,
        source: &Package,
        deck_index: usize,
        expected_slide_size: (u64, u64),
    ) -> Result<(), AppError> {
        let presentation_xml = required_entry(self.task_id, source, PRESENTATION_XML)?;
        let source_content_types = ContentTypes::parse(
            self.task_id,
            required_entry(self.task_id, source, CONTENT_TYPES_XML)?,
        )?;
        if slide_size(self.task_id, presentation_xml)? != expected_slide_size {
            return Err(processing_error(
                self.task_id,
                "PPTX inputs use different slide dimensions; merging them would change slide layout",
            ));
        }
        reject_unsupported_presentation_metadata(self.task_id, presentation_xml)?;

        let source_relationships_xml = required_entry(self.task_id, source, PRESENTATION_RELS)?;
        let source_relationships = parse_relationships(self.task_id, source_relationships_xml)?;
        validate_root_relationships(self.task_id, source, &source_relationships, &self.package)?;
        let source_relationship_by_id = source_relationships
            .iter()
            .map(|relationship| (relationship.id.as_str(), relationship))
            .collect::<HashMap<_, _>>();
        let source_slides = list_entries(self.task_id, presentation_xml, "sldIdLst", "sldId")?;
        if source_slides.is_empty() {
            return Err(processing_error(
                self.task_id,
                "an input PPTX presentation contains no slides",
            ));
        }
        let mut copied_parts = HashMap::new();
        let mut new_relationships = Vec::new();
        let source_slide_count = source_slides.len();
        let mut new_slide_ids = Vec::new();

        for slide in source_slides {
            let source_relationship_id = required_attribute(self.task_id, &slide, "r:id")?;
            let relationship = source_relationship_by_id
                .get(source_relationship_id.as_str())
                .ok_or_else(|| {
                    processing_error(
                        self.task_id,
                        "presentation slide references a missing package relationship",
                    )
                })?;
            if relationship.target_mode.as_deref() == Some("External") {
                return Err(processing_error(
                    self.task_id,
                    "a slide relationship points to an external presentation part",
                ));
            }
            if !relationship.kind.ends_with("/slide") {
                return Err(processing_error(
                    self.task_id,
                    "presentation slide relationship has an unexpected relationship type",
                ));
            }
            let source_part = resolve_target(self.task_id, PRESENTATION_XML, &relationship.target)?;
            let destination_part = copy_part_graph(
                self.task_id,
                source,
                &source_content_types,
                &mut self.package,
                &mut self.content_types,
                &mut copied_parts,
                &source_part,
                deck_index,
            )?;
            let relationship_id = self.allocate_relationship_id()?;
            new_relationships.push(Relationship {
                id: relationship_id.clone(),
                kind: relationship.kind.clone(),
                target: relative_target(PRESENTATION_XML, &destination_part),
                target_mode: None,
            });
            let slide_id = self.allocate_slide_id()?;
            new_slide_ids.push(XmlElement {
                name: "p:sldId".to_owned(),
                attributes: vec![
                    ("id".to_owned(), slide_id.to_string()),
                    ("r:id".to_owned(), relationship_id),
                ],
            });
        }

        self.copy_master_relationships(
            source,
            &source_content_types,
            presentation_xml,
            &source_relationships,
            &mut copied_parts,
            deck_index,
            &mut new_relationships,
        )?;
        self.copy_auxiliary_masters(
            source,
            &source_content_types,
            presentation_xml,
            &source_relationships,
            &mut copied_parts,
            deck_index,
            "notesMasterIdLst",
            "notesMasterId",
            "/notesMaster",
            &mut new_relationships,
        )?;
        self.copy_auxiliary_masters(
            source,
            &source_content_types,
            presentation_xml,
            &source_relationships,
            &mut copied_parts,
            deck_index,
            "handoutMasterIdLst",
            "handoutMasterId",
            "/handoutMaster",
            &mut new_relationships,
        )?;
        self.copy_root_assets(
            source,
            &source_content_types,
            &source_relationships,
            &mut copied_parts,
            deck_index,
            &mut new_relationships,
        )?;

        if !new_slide_ids.is_empty() {
            let xml = required_entry(self.task_id, &self.package, PRESENTATION_XML)?;
            self.package.insert(
                PRESENTATION_XML.to_owned(),
                append_xml_children(self.task_id, xml, "sldIdLst", new_slide_ids)?,
            );
        }
        if !new_relationships.is_empty() {
            let xml = required_entry(self.task_id, &self.package, PRESENTATION_RELS)?;
            let children = new_relationships
                .into_iter()
                .map(|relationship| relationship_element(relationship, self.task_id))
                .collect::<Result<Vec<_>, _>>()?;
            self.package.insert(
                PRESENTATION_RELS.to_owned(),
                append_xml_children(self.task_id, xml, "Relationships", children)?,
            );
        }
        self.expected_slide_count = self
            .expected_slide_count
            .checked_add(source_slide_count)
            .ok_or_else(|| processing_error(self.task_id, "slide count overflow"))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_master_relationships(
        &mut self,
        source: &Package,
        source_content_types: &ContentTypes,
        presentation_xml: &[u8],
        source_relationships: &[Relationship],
        copied_parts: &mut HashMap<String, String>,
        deck_index: usize,
        new_relationships: &mut Vec<Relationship>,
    ) -> Result<(), AppError> {
        let masters = list_entries(
            self.task_id,
            presentation_xml,
            "sldMasterIdLst",
            "sldMasterId",
        )?;
        let relationship_by_id = source_relationships
            .iter()
            .map(|relationship| (relationship.id.as_str(), relationship))
            .collect::<HashMap<_, _>>();
        let mut new_master_ids = Vec::new();
        for master in masters {
            let source_relationship_id = required_attribute(self.task_id, &master, "r:id")?;
            let relationship = relationship_by_id
                .get(source_relationship_id.as_str())
                .ok_or_else(|| {
                    processing_error(
                        self.task_id,
                        "slide master references a missing package relationship",
                    )
                })?;
            if !relationship.kind.ends_with("/slideMaster")
                || relationship.target_mode.as_deref() == Some("External")
            {
                return Err(processing_error(
                    self.task_id,
                    "presentation contains an unsupported slide master relationship",
                ));
            }
            let source_part = resolve_target(self.task_id, PRESENTATION_XML, &relationship.target)?;
            let destination_part = copy_part_graph(
                self.task_id,
                source,
                source_content_types,
                &mut self.package,
                &mut self.content_types,
                copied_parts,
                &source_part,
                deck_index,
            )?;
            let relationship_id = self.allocate_relationship_id()?;
            new_relationships.push(Relationship {
                id: relationship_id.clone(),
                kind: relationship.kind.clone(),
                target: relative_target(PRESENTATION_XML, &destination_part),
                target_mode: None,
            });
            let id = self.allocate_master_id()?;
            new_master_ids.push(XmlElement {
                name: "p:sldMasterId".to_owned(),
                attributes: vec![
                    ("id".to_owned(), id.to_string()),
                    ("r:id".to_owned(), relationship_id),
                ],
            });
        }
        if !new_master_ids.is_empty() {
            let xml = required_entry(self.task_id, &self.package, PRESENTATION_XML)?;
            self.package.insert(
                PRESENTATION_XML.to_owned(),
                append_xml_children(self.task_id, xml, "sldMasterIdLst", new_master_ids)?,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_auxiliary_masters(
        &mut self,
        source: &Package,
        source_content_types: &ContentTypes,
        presentation_xml: &[u8],
        source_relationships: &[Relationship],
        copied_parts: &mut HashMap<String, String>,
        deck_index: usize,
        list_name: &str,
        item_name: &str,
        relation_suffix: &str,
        new_relationships: &mut Vec<Relationship>,
    ) -> Result<(), AppError> {
        let masters = list_entries(self.task_id, presentation_xml, list_name, item_name)?;
        let relationship_by_id = source_relationships
            .iter()
            .map(|relationship| (relationship.id.as_str(), relationship))
            .collect::<HashMap<_, _>>();
        let mut new_ids = Vec::new();
        for master in masters {
            let source_relationship_id = required_attribute(self.task_id, &master, "r:id")?;
            let relationship = relationship_by_id
                .get(source_relationship_id.as_str())
                .ok_or_else(|| {
                    processing_error(
                        self.task_id,
                        "auxiliary master references a missing package relationship",
                    )
                })?;
            if !relationship.kind.ends_with(relation_suffix)
                || relationship.target_mode.as_deref() == Some("External")
            {
                return Err(processing_error(
                    self.task_id,
                    "presentation contains an unsupported auxiliary master relationship",
                ));
            }
            let source_part = resolve_target(self.task_id, PRESENTATION_XML, &relationship.target)?;
            let destination_part = copy_part_graph(
                self.task_id,
                source,
                source_content_types,
                &mut self.package,
                &mut self.content_types,
                copied_parts,
                &source_part,
                deck_index,
            )?;
            let relationship_id = self.allocate_relationship_id()?;
            new_relationships.push(Relationship {
                id: relationship_id.clone(),
                kind: relationship.kind.clone(),
                target: relative_target(PRESENTATION_XML, &destination_part),
                target_mode: None,
            });
            new_ids.push(XmlElement {
                name: format!("p:{item_name}"),
                attributes: vec![("r:id".to_owned(), relationship_id)],
            });
        }
        if !new_ids.is_empty() {
            let xml = required_entry(self.task_id, &self.package, PRESENTATION_XML)?;
            self.package.insert(
                PRESENTATION_XML.to_owned(),
                append_xml_children(self.task_id, xml, list_name, new_ids)?,
            );
        }
        Ok(())
    }

    fn copy_root_assets(
        &mut self,
        source: &Package,
        source_content_types: &ContentTypes,
        source_relationships: &[Relationship],
        copied_parts: &mut HashMap<String, String>,
        deck_index: usize,
        new_relationships: &mut Vec<Relationship>,
    ) -> Result<(), AppError> {
        for relationship in source_relationships.iter().filter(|relationship| {
            ["/theme", "/printerSettings"]
                .iter()
                .any(|suffix| relationship.kind.ends_with(suffix))
        }) {
            if relationship.target_mode.as_deref() == Some("External") {
                return Err(processing_error(
                    self.task_id,
                    "presentation root assets cannot use external relationships",
                ));
            }
            let source_part = resolve_target(self.task_id, PRESENTATION_XML, &relationship.target)?;
            let destination_part = copy_part_graph(
                self.task_id,
                source,
                source_content_types,
                &mut self.package,
                &mut self.content_types,
                copied_parts,
                &source_part,
                deck_index,
            )?;
            let relationship_id = self.allocate_relationship_id()?;
            new_relationships.push(Relationship {
                id: relationship_id,
                kind: relationship.kind.clone(),
                target: relative_target(PRESENTATION_XML, &destination_part),
                target_mode: None,
            });
        }
        Ok(())
    }

    fn allocate_relationship_id(&mut self) -> Result<String, AppError> {
        for _ in 0..MAX_OFFICE_PACKAGE_ENTRIES {
            let id = format!("rId{}", self.next_relationship_id);
            self.next_relationship_id = self
                .next_relationship_id
                .checked_add(1)
                .ok_or_else(|| processing_error(self.task_id, "relationship ID overflow"))?;
            if self.used_relationship_ids.insert(id.clone()) {
                return Ok(id);
            }
        }
        Err(processing_error(
            self.task_id,
            "could not allocate a unique presentation relationship ID",
        ))
    }

    fn allocate_slide_id(&mut self) -> Result<u64, AppError> {
        let id = self.next_slide_id;
        if id > i32::MAX as u64 {
            return Err(processing_error(
                self.task_id,
                "slide ID range is exhausted",
            ));
        }
        self.next_slide_id += 1;
        Ok(id)
    }

    fn allocate_master_id(&mut self) -> Result<u64, AppError> {
        let id = self.next_master_id;
        self.next_master_id = self
            .next_master_id
            .checked_add(1)
            .ok_or_else(|| processing_error(self.task_id, "slide master ID overflow"))?;
        Ok(id)
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_part_graph(
    task_id: &str,
    source: &Package,
    source_content_types: &ContentTypes,
    destination: &mut Package,
    content_types: &mut ContentTypes,
    copied_parts: &mut HashMap<String, String>,
    source_part: &str,
    deck_index: usize,
) -> Result<String, AppError> {
    if let Some(destination_part) = copied_parts.get(source_part) {
        return Ok(destination_part.clone());
    }
    let bytes = required_entry(task_id, source, source_part)?.to_vec();
    let destination_part = allocate_part_name(source_part, deck_index, destination);
    copied_parts.insert(source_part.to_owned(), destination_part.clone());
    content_types.add_part(
        task_id,
        source_content_types,
        source_part,
        &destination_part,
    )?;
    destination.insert(destination_part.clone(), bytes);

    let source_relationship_path = relationship_part_path(source_part);
    if let Some(relationship_xml) = source.get(&source_relationship_path) {
        let relationships = parse_relationships(task_id, relationship_xml)?;
        let mut target_map = HashMap::new();
        for relationship in relationships {
            if relationship.target_mode.as_deref() == Some("External") {
                continue;
            }
            let source_target = resolve_target(task_id, source_part, &relationship.target)?;
            if !source.contains_key(&source_target) {
                return Err(processing_error(
                    task_id,
                    format!(
                        "package relationship target is missing: {}",
                        relationship.target
                    ),
                ));
            }
            let destination_target = copy_part_graph(
                task_id,
                source,
                source_content_types,
                destination,
                content_types,
                copied_parts,
                &source_target,
                deck_index,
            )?;
            target_map.insert(
                relationship.target,
                relative_target(&destination_part, &destination_target),
            );
        }
        let rewritten = rewrite_relationship_targets(task_id, relationship_xml, &target_map)?;
        let destination_relationship_path = relationship_part_path(&destination_part);
        content_types.add_part(
            task_id,
            source_content_types,
            &source_relationship_path,
            &destination_relationship_path,
        )?;
        destination.insert(destination_relationship_path, rewritten);
    }
    Ok(destination_part)
}

impl ContentTypes {
    fn parse(task_id: &str, xml: &[u8]) -> Result<Self, AppError> {
        let mut catalog = Self::default();
        for (name, attributes) in xml_elements(task_id, xml)? {
            let content_type = attributes
                .iter()
                .find(|(key, _)| key == "ContentType")
                .map(|(_, value)| value.clone());
            let Some(content_type) = content_type else {
                continue;
            };
            match name.as_str() {
                "Default" => {
                    let extension = attribute(&attributes, "Extension").ok_or_else(|| {
                        processing_error(task_id, "content type default has no extension")
                    })?;
                    catalog
                        .defaults
                        .insert(extension.to_ascii_lowercase(), content_type);
                }
                "Override" => {
                    let part_name = attribute(&attributes, "PartName").ok_or_else(|| {
                        processing_error(task_id, "content type override has no part name")
                    })?;
                    let decoded = percent_decode(task_id, part_name.trim_start_matches('/'))?;
                    catalog
                        .overrides
                        .insert(format!("/{}", decoded.to_ascii_lowercase()), content_type);
                }
                _ => {}
            }
        }
        Ok(catalog)
    }

    fn add_part(
        &mut self,
        task_id: &str,
        source_content_types: &Self,
        source_part: &str,
        destination_part: &str,
    ) -> Result<(), AppError> {
        let source_override = format!("/{}", source_part.to_ascii_lowercase());
        let content_type = if let Some(content_type) =
            source_content_types.overrides.get(&source_override)
        {
            content_type.clone()
        } else {
            let extension = source_part
                .rsplit_once('.')
                .map(|(_, extension)| extension.to_ascii_lowercase())
                .ok_or_else(|| processing_error(task_id, "Office part has no file extension"))?;
            source_content_types
                .defaults
                .get(&extension)
                .cloned()
                .ok_or_else(|| {
                    processing_error(
                        task_id,
                        format!("Office part has no registered content type: {source_part}"),
                    )
                })?
        };
        let destination_override = format!("/{}", encode_package_path(destination_part));
        let destination_override_key = format!("/{}", destination_part.to_ascii_lowercase());
        if let Some(existing) = self.overrides.get(&destination_override_key) {
            if existing != &content_type {
                return Err(processing_error(
                    task_id,
                    "conflicting content type for a copied Office part",
                ));
            }
            return Ok(());
        }

        let extension = source_part
            .rsplit_once('.')
            .map(|(_, value)| value.to_ascii_lowercase());
        let can_use_default = extension
            .as_ref()
            .and_then(|extension| self.defaults.get(extension))
            .is_some_and(|existing| existing == &content_type);
        if !can_use_default {
            self.overrides
                .insert(destination_override_key, content_type.clone());
            self.additions.push(XmlElement {
                name: "Override".to_owned(),
                attributes: vec![
                    ("PartName".to_owned(), destination_override),
                    ("ContentType".to_owned(), content_type),
                ],
            });
        }
        Ok(())
    }
}

fn read_package(task_id: &str, path: &Path) -> Result<Package, AppError> {
    let file = File::open(path).map_err(|error| processing_error(task_id, error))?;
    let mut archive = ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
    if archive.len() > MAX_OFFICE_PACKAGE_ENTRIES {
        return Err(processing_error(
            task_id,
            "Office package contains too many entries",
        ));
    }
    let mut package = BTreeMap::new();
    let mut total_size = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| processing_error(task_id, error))?;
        if entry.is_dir() {
            continue;
        }
        if entry.enclosed_name().is_none() {
            return Err(processing_error(
                task_id,
                "Office package contains an unsafe entry path",
            ));
        }
        total_size = total_size
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_OFFICE_PACKAGE_BYTES)
            .ok_or_else(|| {
                processing_error(task_id, "Office package exceeds the expanded size limit")
            })?;
        let name = entry
            .name()
            .map_err(|error| processing_error(task_id, error))?
            .into_owned();
        let mut bytes = Vec::with_capacity(
            usize::try_from(entry.size()).map_err(|error| processing_error(task_id, error))?,
        );
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| processing_error(task_id, error))?;
        if package.insert(name, bytes).is_some() {
            return Err(processing_error(
                task_id,
                "Office package contains duplicate entry names",
            ));
        }
    }
    Ok(package)
}

fn package_expanded_size(task_id: &str, path: &Path) -> Result<u64, AppError> {
    let file = File::open(path).map_err(|error| processing_error(task_id, error))?;
    let mut archive = ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
    if archive.len() > MAX_OFFICE_PACKAGE_ENTRIES {
        return Err(processing_error(
            task_id,
            "Office package contains too many entries",
        ));
    }
    let mut total_size = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| processing_error(task_id, error))?;
        if entry.is_dir() {
            continue;
        }
        if entry.enclosed_name().is_none() {
            return Err(processing_error(
                task_id,
                "Office package contains an unsafe entry path",
            ));
        }
        total_size = total_size
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_OFFICE_PACKAGE_BYTES)
            .ok_or_else(|| {
                processing_error(task_id, "Office package exceeds the expanded size limit")
            })?;
    }
    Ok(total_size)
}

fn write_package(task_id: &str, path: &Path, package: &Package) -> Result<(), AppError> {
    if package.len() > MAX_OFFICE_PACKAGE_ENTRIES {
        return Err(processing_error(
            task_id,
            "merged Office package contains too many entries",
        ));
    }
    package
        .values()
        .try_fold(0u64, |total, bytes| total.checked_add(bytes.len() as u64))
        .filter(|size| *size <= MAX_OFFICE_PACKAGE_BYTES)
        .ok_or_else(|| {
            processing_error(
                task_id,
                "merged Office package exceeds the expanded size limit",
            )
        })?;
    let file = File::create(path).map_err(|error| processing_error(task_id, error))?;
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, contents) in package {
        writer
            .start_file(name, options)
            .map_err(|error| processing_error(task_id, error))?;
        writer
            .write_all(contents)
            .map_err(|error| processing_error(task_id, error))?;
    }
    writer
        .finish()
        .map_err(|error| processing_error(task_id, error))?;
    let size = fs::metadata(path)
        .map_err(|error| processing_error(task_id, error))?
        .len();
    if size > MAX_OFFICE_OUTPUT_BYTES {
        let _ = fs::remove_file(path);
        return Err(AppError::FileTooLarge {
            size_bytes: size,
            max_bytes: MAX_OFFICE_OUTPUT_BYTES,
        });
    }
    Ok(())
}

fn validate_package_graph(
    task_id: &str,
    package: &Package,
    expected_slide_count: usize,
) -> Result<(), AppError> {
    let presentation = required_entry(task_id, package, PRESENTATION_XML)?;
    let slides = list_entries(task_id, presentation, "sldIdLst", "sldId")?;
    if slides.len() != expected_slide_count {
        return Err(processing_error(
            task_id,
            "merged presentation slide count did not match the copied slides",
        ));
    }
    let content_types = ContentTypes::parse(
        task_id,
        required_entry(task_id, package, CONTENT_TYPES_XML)?,
    )?;
    for part_name in content_types.overrides.keys() {
        let part_path = part_name.trim_start_matches('/');
        if !package
            .keys()
            .any(|package_path| package_path.eq_ignore_ascii_case(part_path))
        {
            return Err(processing_error(
                task_id,
                format!("content types reference a missing package part: {part_path}"),
            ));
        }
    }
    for (rels_path, relationship_xml) in package.iter().filter(|(path, _)| path.ends_with(".rels"))
    {
        let source_part = source_part_for_relationships(task_id, rels_path)?;
        for relationship in parse_relationships(task_id, relationship_xml)? {
            if relationship.target_mode.as_deref() == Some("External") {
                continue;
            }
            let target = resolve_target(task_id, &source_part, &relationship.target)?;
            if !package.contains_key(&target) {
                return Err(processing_error(
                    task_id,
                    format!("merged package has a dangling relationship target: {target}"),
                ));
            }
        }
    }
    Ok(())
}

fn validate_root_relationships(
    task_id: &str,
    source: &Package,
    source_relationships: &[Relationship],
    destination: &Package,
) -> Result<(), AppError> {
    let destination_relationships = parse_relationships(
        task_id,
        required_entry(task_id, destination, PRESENTATION_RELS)?,
    )?;
    for relationship in source_relationships {
        if [
            "/slide",
            "/slideMaster",
            "/notesMaster",
            "/handoutMaster",
            "/theme",
            "/printerSettings",
        ]
        .iter()
        .any(|suffix| relationship.kind.ends_with(suffix))
        {
            continue;
        }
        if ["/presProps", "/viewProps", "/tableStyles"]
            .iter()
            .any(|suffix| relationship.kind.ends_with(suffix))
        {
            if relationship.target_mode.as_deref() == Some("External") {
                return Err(processing_error(
                    task_id,
                    "presentation settings cannot reference external parts",
                ));
            }
            let source_part = resolve_target(task_id, PRESENTATION_XML, &relationship.target)?;
            let destination_relationship = destination_relationships
                .iter()
                .find(|candidate| candidate.kind == relationship.kind)
                .ok_or_else(|| {
                    processing_error(
                        task_id,
                        "input presentation has global settings missing from the base presentation",
                    )
                })?;
            if destination_relationship.target_mode.as_deref() == Some("External") {
                return Err(processing_error(
                    task_id,
                    "base presentation settings reference external parts",
                ));
            }
            let destination_part =
                resolve_target(task_id, PRESENTATION_XML, &destination_relationship.target)?;
            if source.get(&source_part) != destination.get(&destination_part) {
                return Err(processing_error(
                    task_id,
                    "input presentations have different global presentation settings",
                ));
            }
            continue;
        }
        return Err(processing_error(
            task_id,
            format!(
                "unsupported presentation-level relationship type: {}",
                relationship.kind
            ),
        ));
    }
    Ok(())
}

fn required_entry<'a>(
    task_id: &str,
    package: &'a Package,
    name: &str,
) -> Result<&'a [u8], AppError> {
    package
        .get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| processing_error(task_id, format!("Office package is missing {name}")))
}

fn parse_relationships(task_id: &str, xml: &[u8]) -> Result<Vec<Relationship>, AppError> {
    let mut relationships = Vec::new();
    for (name, attributes) in xml_elements(task_id, xml)? {
        if name != "Relationship" {
            continue;
        }
        let id = attribute(&attributes, "Id")
            .ok_or_else(|| processing_error(task_id, "package relationship has no ID"))?;
        let kind = attribute(&attributes, "Type")
            .ok_or_else(|| processing_error(task_id, "package relationship has no type"))?;
        let target = attribute(&attributes, "Target")
            .ok_or_else(|| processing_error(task_id, "package relationship has no target"))?;
        relationships.push(Relationship {
            id,
            kind,
            target,
            target_mode: attribute(&attributes, "TargetMode"),
        });
    }
    Ok(relationships)
}

fn list_entries(
    task_id: &str,
    xml: &[u8],
    list_name: &str,
    item_name: &str,
) -> Result<Vec<Vec<(String, String)>>, AppError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut stack = Vec::<Vec<u8>>::new();
    let mut entries = Vec::new();
    loop {
        match reader
            .read_event_into(&mut buffer)
            .map_err(|error| processing_error(task_id, error))?
        {
            Event::Start(start) => {
                let local = start.name().local_name().as_ref().to_vec();
                if local == item_name.as_bytes()
                    && stack
                        .last()
                        .is_some_and(|parent| parent == list_name.as_bytes())
                {
                    entries.push(read_attributes(task_id, &reader, &start)?);
                }
                stack.push(local);
            }
            Event::Empty(start) => {
                let local = start.name().local_name().as_ref().to_vec();
                if local == item_name.as_bytes()
                    && stack
                        .last()
                        .is_some_and(|parent| parent == list_name.as_bytes())
                {
                    entries.push(read_attributes(task_id, &reader, &start)?);
                }
            }
            Event::End(_) => {
                stack.pop();
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(entries)
}

fn xml_elements(task_id: &str, xml: &[u8]) -> Result<Vec<ParsedXmlElement>, AppError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut elements = Vec::new();
    loop {
        match reader
            .read_event_into(&mut buffer)
            .map_err(|error| processing_error(task_id, error))?
        {
            Event::Start(start) | Event::Empty(start) => {
                let name = String::from_utf8_lossy(start.name().local_name().as_ref()).into_owned();
                elements.push((name, read_attributes(task_id, &reader, &start)?));
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(elements)
}

fn read_attributes(
    task_id: &str,
    reader: &Reader<&[u8]>,
    start: &BytesStart<'_>,
) -> Result<Vec<(String, String)>, AppError> {
    start
        .attributes()
        .with_checks(false)
        .map(|attribute| {
            let attribute = attribute.map_err(|error| processing_error(task_id, error))?;
            let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
            let value = attribute
                .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|error| processing_error(task_id, error))?
                .into_owned();
            Ok((key, value))
        })
        .collect()
}

fn attribute(attributes: &[(String, String)], name: &str) -> Option<String> {
    attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn required_attribute(
    task_id: &str,
    attributes: &[(String, String)],
    name: &str,
) -> Result<String, AppError> {
    attribute(attributes, name)
        .or_else(|| {
            (name == "r:id")
                .then(|| {
                    attributes
                        .iter()
                        .find(|(key, _)| key.ends_with(":id"))
                        .map(|(_, value)| value.clone())
                })
                .flatten()
        })
        .ok_or_else(|| processing_error(task_id, format!("presentation element has no {name}")))
}

fn slide_size(task_id: &str, xml: &[u8]) -> Result<(u64, u64), AppError> {
    let element = xml_elements(task_id, xml)?
        .into_iter()
        .find(|(name, _)| name == "sldSz")
        .ok_or_else(|| processing_error(task_id, "presentation has no slide-size definition"))?;
    let width = attribute(&element.1, "cx")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| processing_error(task_id, "presentation has an invalid slide width"))?;
    let height = attribute(&element.1, "cy")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| processing_error(task_id, "presentation has an invalid slide height"))?;
    Ok((width, height))
}

fn next_attribute_id(
    elements: &[Vec<(String, String)>],
    attribute_name: &str,
    minimum: u64,
    task_id: &str,
) -> Result<u64, AppError> {
    let maximum = elements
        .iter()
        .filter_map(|attributes| attribute(attributes, attribute_name))
        .filter_map(|value| value.parse::<u64>().ok())
        .max()
        .unwrap_or(minimum);
    maximum
        .checked_add(1)
        .map(|id| id.max(minimum))
        .ok_or_else(|| processing_error(task_id, "presentation ID range is exhausted"))
}

fn next_numeric_id<'a>(
    ids: impl Iterator<Item = &'a str>,
    prefix: &str,
    task_id: &str,
) -> Result<u64, AppError> {
    let maximum = ids
        .filter_map(|id| id.strip_prefix(prefix))
        .filter_map(|value| value.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    maximum
        .checked_add(1)
        .ok_or_else(|| processing_error(task_id, "presentation relationship ID overflow"))
}

fn relationship_element(relationship: Relationship, task_id: &str) -> Result<XmlElement, AppError> {
    let mut attributes = vec![
        ("Id".to_owned(), relationship.id),
        ("Type".to_owned(), relationship.kind),
        ("Target".to_owned(), relationship.target),
    ];
    if let Some(target_mode) = relationship.target_mode {
        if target_mode != "External" {
            return Err(processing_error(
                task_id,
                "invalid relationship target mode",
            ));
        }
        attributes.push(("TargetMode".to_owned(), target_mode));
    }
    Ok(XmlElement {
        name: "Relationship".to_owned(),
        attributes,
    })
}

fn append_xml_children(
    task_id: &str,
    xml: &[u8],
    parent_name: &str,
    children: Vec<XmlElement>,
) -> Result<Vec<u8>, AppError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::with_capacity(xml.len() + children.len() * 128));
    let mut buffer = Vec::new();
    let mut inserted = false;
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| processing_error(task_id, error))?;
        if matches!(&event, Event::End(end) if end.name().local_name().as_ref() == parent_name.as_bytes())
        {
            for child in &children {
                write_xml_child(task_id, &mut writer, child)?;
            }
            inserted = true;
        }
        let is_eof = matches!(event, Event::Eof);
        writer
            .write_event(event.into_owned())
            .map_err(|error| processing_error(task_id, error))?;
        buffer.clear();
        if is_eof {
            break;
        }
    }
    if !inserted {
        return Err(processing_error(
            task_id,
            format!("presentation XML is missing the {parent_name} element"),
        ));
    }
    Ok(writer.into_inner())
}

fn write_xml_child(
    task_id: &str,
    writer: &mut Writer<Vec<u8>>,
    child: &XmlElement,
) -> Result<(), AppError> {
    let mut element = BytesStart::new(child.name.as_str());
    for (key, value) in &child.attributes {
        element.push_attribute((key.as_str(), value.as_str()));
    }
    writer
        .write_event(Event::Empty(element))
        .map_err(|error| processing_error(task_id, error))
}

fn rewrite_relationship_targets(
    task_id: &str,
    xml: &[u8],
    targets: &HashMap<String, String>,
) -> Result<Vec<u8>, AppError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::with_capacity(xml.len()));
    let mut buffer = Vec::new();
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| processing_error(task_id, error))?;
        match event {
            Event::Start(start) => {
                let rewritten = rewrite_relationship_element(task_id, &reader, &start, targets)?;
                writer
                    .write_event(Event::Start(rewritten))
                    .map_err(|error| processing_error(task_id, error))?;
            }
            Event::Empty(start) => {
                let rewritten = rewrite_relationship_element(task_id, &reader, &start, targets)?;
                writer
                    .write_event(Event::Empty(rewritten))
                    .map_err(|error| processing_error(task_id, error))?;
            }
            Event::Eof => break,
            other => writer
                .write_event(other.into_owned())
                .map_err(|error| processing_error(task_id, error))?,
        }
        buffer.clear();
    }
    Ok(writer.into_inner())
}

fn rewrite_relationship_element(
    task_id: &str,
    reader: &Reader<&[u8]>,
    start: &BytesStart<'_>,
    targets: &HashMap<String, String>,
) -> Result<BytesStart<'static>, AppError> {
    if start.name().local_name().as_ref() != b"Relationship" {
        return Ok(start.to_owned());
    }
    let mut rewritten =
        BytesStart::new(String::from_utf8_lossy(start.name().as_ref()).into_owned());
    for (key, value) in read_attributes(task_id, reader, start)? {
        if key == "Target" {
            if let Some(target) = targets.get(&value) {
                rewritten.push_attribute((key.as_str(), target.as_str()));
                continue;
            }
        }
        rewritten.push_attribute((key.as_str(), value.as_str()));
    }
    Ok(rewritten)
}

fn reject_unsupported_presentation_metadata(
    task_id: &str,
    presentation_xml: &[u8],
) -> Result<(), AppError> {
    let xml =
        std::str::from_utf8(presentation_xml).map_err(|error| processing_error(task_id, error))?;
    if xml.contains("sectionLst") || xml.contains("custShowLst") {
        return Err(processing_error(
            task_id,
            "PPTX presentations with sections or custom slide shows cannot be merged without changing their semantics",
        ));
    }
    Ok(())
}

fn allocate_part_name(source_part: &str, deck_index: usize, destination: &Package) -> String {
    let (directory, filename) = source_part.rsplit_once('/').unwrap_or(("", source_part));
    let prefixed = format!("merged{deck_index}_{filename}");
    let mut candidate = if directory.is_empty() {
        prefixed
    } else {
        format!("{directory}/{prefixed}")
    };
    let mut suffix = 1u64;
    while destination.contains_key(&candidate) {
        let (stem, extension) = candidate
            .rsplit_once('.')
            .map(|(stem, extension)| (stem.to_owned(), Some(extension.to_owned())))
            .unwrap_or((candidate.clone(), None));
        candidate = match extension {
            Some(extension) => format!("{stem}_{suffix}.{extension}"),
            None => format!("{stem}_{suffix}"),
        };
        suffix += 1;
    }
    candidate
}

fn relationship_part_path(part_path: &str) -> String {
    let (directory, filename) = part_path.rsplit_once('/').unwrap_or(("", part_path));
    if directory.is_empty() {
        format!("_rels/{filename}.rels")
    } else {
        format!("{directory}/_rels/{filename}.rels")
    }
}

fn source_part_for_relationships(task_id: &str, path: &str) -> Result<String, AppError> {
    let Some((directory, filename)) = path.rsplit_once("/_rels/") else {
        if let Some(filename) = path.strip_prefix("_rels/") {
            let Some(part) = filename.strip_suffix(".rels") else {
                return Err(processing_error(
                    task_id,
                    "invalid root relationship part name",
                ));
            };
            return Ok(part.to_owned());
        }
        return Err(processing_error(
            task_id,
            "invalid relationship part location",
        ));
    };
    let filename = filename
        .strip_suffix(".rels")
        .ok_or_else(|| processing_error(task_id, "invalid relationship part file name"))?;
    Ok(format!("{directory}/{filename}"))
}

fn resolve_target(task_id: &str, source_part: &str, target: &str) -> Result<String, AppError> {
    if target.contains(['?', '#', '\\']) {
        return Err(processing_error(
            task_id,
            "internal package relationship has an unsupported URI target",
        ));
    }
    let target = percent_decode(task_id, target)?;
    let mut components = Vec::<&str>::new();
    if !target.starts_with('/') {
        if let Some(directory) = source_part.rsplit_once('/').map(|(directory, _)| directory) {
            components.extend(
                directory
                    .split('/')
                    .filter(|component| !component.is_empty()),
            );
        }
    }
    for component in target.trim_start_matches('/').split('/') {
        match component {
            "" | "." => {}
            ".." => {
                if components.pop().is_none() {
                    return Err(processing_error(
                        task_id,
                        "internal package relationship escapes the package root",
                    ));
                }
            }
            value => components.push(value),
        }
    }
    if components.is_empty() {
        return Err(processing_error(
            task_id,
            "internal package relationship resolves to the package root",
        ));
    }
    Ok(components.join("/"))
}

fn relative_target(source_part: &str, destination_part: &str) -> String {
    let source_directory = source_part
        .rsplit_once('/')
        .map(|(directory, _)| directory)
        .unwrap_or_default();
    let source_components = source_directory
        .split('/')
        .filter(|component| !component.is_empty())
        .collect::<Vec<_>>();
    let destination_components = destination_part
        .split('/')
        .filter(|component| !component.is_empty())
        .collect::<Vec<_>>();
    let common = source_components
        .iter()
        .zip(&destination_components)
        .take_while(|(left, right)| left == right)
        .count();
    let mut target_components = vec![".."; source_components.len() - common];
    target_components.extend(destination_components[common..].iter().copied());
    target_components
        .into_iter()
        .map(percent_encode)
        .collect::<Vec<_>>()
        .join("/")
}

fn percent_decode(task_id: &str, value: &str) -> Result<String, AppError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(processing_error(
                    task_id,
                    "invalid percent escape in package URI",
                ));
            }
            let high = hex_digit(bytes[index + 1]).ok_or_else(|| {
                processing_error(task_id, "invalid percent escape in package URI")
            })?;
            let low = hex_digit(bytes[index + 2]).ok_or_else(|| {
                processing_error(task_id, "invalid percent escape in package URI")
            })?;
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|error| processing_error(task_id, error))
}

fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn encode_package_path(value: &str) -> String {
    value
        .split('/')
        .map(percent_encode)
        .collect::<Vec<_>>()
        .join("/")
}
