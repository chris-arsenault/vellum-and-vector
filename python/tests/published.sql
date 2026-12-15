-- Three published maps. Two owned by the same subject, one by another.
INSERT INTO map.revisions(map_id, revision, complete, world_id, name, primary_space_id,
 profile, region_level, region_next_area, region_subdivision, region_minimum_width, region_enabled,
 footprint, bounds, parent_map_id, parent_revision)
SELECT ('00000000-0000-0000-0000-00000000000'||n)::uuid,
 '00000000-0000-0000-0000-000000000010', true,
 '00000000-0000-0000-0000-000000000001','Island '||n,
 '00000000-0000-0000-0000-000000000020','world',0,100,2,1,true,
 ST_MakeEnvelope(0,0,10,10,0),ARRAY[0,0,10,10],
 CASE WHEN n>1 THEN '00000000-0000-0000-0000-000000000001'::uuid END,
 CASE WHEN n>1 THEN '00000000-0000-0000-0000-000000000010'::uuid END
FROM generate_series(1,3) n;
INSERT INTO map.heads SELECT map_id,revision FROM map.revisions;
INSERT INTO map.owners(map_id,subject) SELECT map_id,CASE name WHEN 'Island 3' THEN 'other' ELSE 'reader' END FROM map.revisions;
INSERT INTO map.spaces SELECT map_id,revision,0,primary_space_id,NULL,bounds,1,0.001,NULL,ARRAY[0,0,0],0,NULL FROM map.revisions;
INSERT INTO map.layers SELECT map_id,revision,0,'rivers',primary_space_id,'Rivers',bounds,'{}',1,
 'water','application/geo+json',NULL,NULL,NULL,'{}','{}',ARRAY['Water'],true,NULL,'{}','{}',ARRAY[2] FROM map.revisions;

INSERT INTO map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,origin,map_only,geometry,attributes,catalog,causes)
SELECT map_id,revision,md5(n::text)::uuid,primary_space_id,'rivers','stream','stream','Beck '||n,
 'natural',false,ST_MakeLine(ST_Point(1,1),ST_Point(2,2)),'{}','{"values":{}}','{}'
 FROM map.revisions CROSS JOIN generate_series(1,257) n WHERE name='Island 1';
INSERT INTO map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,origin,map_only,geometry,attributes,catalog,causes)
SELECT map_id,revision,md5('polygon')::uuid,primary_space_id,'land','lake','lake','Pond',
 'natural',false,ST_MakeEnvelope(3,3,5,5,0),'{}','{"values":{}}','{}'
 FROM map.revisions WHERE name='Island 1';
INSERT INTO map.history SELECT map_id,revision,md5('event')::uuid,jsonb_build_object(
 'id',md5('event')::uuid,'title','Flood','description','Water rose','epoch',NULL,'featureIds','[]'::jsonb,'attributes','{}'::jsonb),0 FROM map.revisions;
INSERT INTO map.entities SELECT map_id,revision,md5('event')::uuid,jsonb_build_object(
 'id',md5('event')::uuid,'name','Otter','kind','town','places',NULL,'people',20) FROM map.revisions;

INSERT INTO map.assets SELECT map_id,revision,'elevation','image/tiff','dem.tif',1194,false FROM map.revisions;
INSERT INTO map.layers SELECT map_id,revision,1,'raster:height',primary_space_id,'Height',bounds,'{}',0,
 'elevation','image/tiff',16,16,0.625,'{}',ARRAY[1],ARRAY['Height'],true,NULL,'{}','{}','{}' FROM map.revisions;
INSERT INTO map.bands SELECT map_id,revision,1,0,'value','Height','m','m',1,NULL,0,255 FROM map.revisions;
INSERT INTO map.samples SELECT map_id,revision,'cell',primary_space_id,footprint,0,0,10,10,true,true,
 1,5,5,NULL,100,true,NULL FROM map.revisions;
INSERT INTO map.history_features SELECT map_id,revision,md5('event')::uuid,md5('polygon')::uuid
 FROM map.revisions WHERE name='Island 1';
INSERT INTO map.feature_types(map_id,revision,layer,ordinal,id,kind,label,path,count,geometries,footprints)
SELECT map_id,revision,0,0,'stream','stream','Stream',ARRAY['Water','Stream'],257,ARRAY[2],false FROM map.revisions;
UPDATE map.features SET catalog=jsonb_build_object('values',jsonb_build_object('status','open','height',10)) WHERE type_id='stream';
INSERT INTO map.registry_columns SELECT map_id,revision,'height','Height',true,0 FROM map.revisions;

UPDATE map.revisions SET real_scale=jsonb_build_object('kind','structure','hexSize','1.5m','acrossFlats',1.5,
 'feet',5,'origin',ARRAY[0,0],'trianglesPerEdge',1,'creatorLayers','[]'::jsonb,'edits',0,
 'authoring','{"groundClasses":[],"coverClasses":[],"latentLayers":[]}'::jsonb,
 'site',jsonb_build_object('buildingId',md5('inn')::uuid,'name','Old Inn','use','inn','address',NULL))
 WHERE name='Island 2';
INSERT INTO map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,origin,map_only,geometry,attributes,catalog,causes)
SELECT map_id,revision,md5('stairs')::uuid,primary_space_id,'vector:structures','stair','stair','Steps',
 'authored',true,ST_Point(5,5),'{}','{"values":{}}','{}' FROM map.revisions WHERE name='Island 2';
INSERT INTO map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,origin,map_only,geometry,attributes,catalog,causes)
SELECT map_id,revision,md5('cave')::uuid,primary_space_id,'vector:caves','cave','cave','Grotto',
 'authored',true,ST_Point(6,5),'{}','{"values":{}}','{}' FROM map.revisions WHERE name='Island 1';
INSERT INTO map.assets SELECT map_id,revision,'ocean','application/geo+json','sea.geojson',15,true FROM map.revisions;
